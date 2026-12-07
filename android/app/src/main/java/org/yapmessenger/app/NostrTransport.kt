package org.yapmessenger.app

import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/** An hourly label this phone should collect (32 hex characters) and the hour it belongs to. */
internal data class WantedLabel(val label: String, val hour: Long)

/** One request to the relays: a label and the time (seconds) to ask from. */
internal data class LabelAsk(val label: String, val since: Long, val hot: Boolean = false)

private const val HOUR_MS = 3_600_000L

/**
 * Which labels to ask the relays for now (docs/proposals/internet-v2-stage1.md, "Collecting").
 *
 * Hot labels are asked every round: this hour's, the next hour's during the last ten minutes of
 * the hour, and the last hour's during the first fifteen minutes of the new one (a message made
 * just before the change may be posted just after it). Every other label in the window is asked
 * when it has not been asked for two hours, so a friend's late post is still found without
 * asking for 27 hours of labels every half minute. `since` is the last time the label was asked
 * (less two minutes of slack), or for a label never asked, shortly before its hour began.
 */
internal fun chooseAsks(wanted: List<WantedLabel>, nowMs: Long, lastAsked: Map<String, Long>, limit: Int = 48): List<LabelAsk> {
    val hourNow = nowMs / HOUR_MS
    val into = nowMs % HOUR_MS
    val nowSeconds = nowMs / 1000
    val hot = ArrayList<LabelAsk>()
    val cold = ArrayList<LabelAsk>()
    for (w in wanted.sortedByDescending { it.hour }) {
        val last = lastAsked[w.label]
        val isHot = w.hour == hourNow || (w.hour == hourNow + 1 && into >= HOUR_MS - 600_000) || (w.hour == hourNow - 1 && into < 900_000)
        if (!isHot && last != null && nowSeconds - last < 7200) continue
        val since = if (last != null) (last - 120).coerceAtLeast(0) else (w.hour * 3600 - 300).coerceAtLeast(0)
        (if (isHot) hot else cold).add(LabelAsk(w.label, since, isHot))
    }
    return (hot + cold).take(limit)
}

/**
 * Messages over the internet (stage 1): each pending envelope is posted to public Nostr relays
 * through Tor, and the labels this phone expects are collected from them. All network work runs
 * on this class's own threads, never on the main thread or the messaging worker, because Tor can
 * take a minute to start. Native code does the work; this class decides when.
 *
 * Logged lines say what happened and how many, never labels, keys, relay addresses or content.
 */
internal class NostrTransport(
    private val directory: File,
    private val enabled: () -> Boolean,
    private val foreground: () -> Boolean,
    /** The labels expected from `since` to `until` (milliseconds). Called on the messaging worker. */
    private val expected: (since: Long, until: Long) -> List<WantedLabel>,
    /** Hands a collected envelope to the endpoint. False when it could not be queued. */
    private val deliver: (ByteArray) -> Boolean,
    /** A post was stored by enough relays: the relay key to acknowledge. */
    private val stored: (String) -> Unit,
    /** Tries to hand the envelope straight to the friend it is for (their contact id); true when they took it. May block for over a minute, so it runs on its own thread beside the relay post. */
    private val direct: (ByteArray, String) -> Boolean = { _, _ -> false },
    /** The envelope was taken directly: the relay key to acknowledge. */
    private val handedOver: (String) -> Unit = {},
    /** A post for this contact was stored by enough relays: time to wake their phone. */
    private val afterStored: (String) -> Unit = {},
    private val log: (String) -> Unit = { MeshLog.i("internet: $it") },
    private val encode: (ByteArray) -> String = ::encodeToken,
    private val native: (String, JSONObject) -> JSONObject = ::nativeInternetCall,
    private val wall: () -> Long = System::currentTimeMillis,
    private val elapsed: () -> Long = SystemClock::elapsedRealtime,
    /** Called with true when the first post starts and false when none is in flight: holds the processor awake so a message sent just before closing Yap still goes. */
    private val hold: (Boolean) -> Unit = {},
) {
    /** Posts run side by side (native does the waiting), so one slow post never holds up the next message. */
    private val poster = ThreadPoolExecutor(3, 3, 30L, TimeUnit.SECONDS, ArrayBlockingQueue(64)) { r -> Thread(r, "yap-internet-post").apply { isDaemon = true } }.apply { allowCoreThreadTimeOut(true) }
    /** Tor start-up and relay warming, off the posting threads. */
    private val warmer = ThreadPoolExecutor(1, 2, 10L, TimeUnit.SECONDS, ArrayBlockingQueue(8)) { r -> Thread(r, "yap-internet-warm").apply { isDaemon = true } }
    /** Collect requests run side by side (up to four), each on its own labels. */
    private val chunkPool = ThreadPoolExecutor(4, 4, 30L, TimeUnit.SECONDS, java.util.concurrent.LinkedBlockingQueue()) { r -> Thread(r, "yap-internet-chunk").apply { isDaemon = true } }.apply { allowCoreThreadTimeOut(true) }
    private val inFlight = AtomicInteger(0)
    private val torStarting = AtomicBoolean(false)
    @Volatile private var torReady = false
    @Volatile private var torRetryAt = 0L
    /** When the last message was queued (elapsed milliseconds), for the "send to offer" timing. */
    @Volatile private var queuedAt = -1L
    /** Each friend's latest sending label (hex) and its hour, most recently used last. Never logged. */
    private val labels = LinkedHashMap<String, Pair<String, Long>>()
    private val warmedAt = HashMap<String, Long>()
    /** Direct attempts run here, in parallel with the relay post, so a slow Tor connect never delays a message. */
    private val directing = ThreadPoolExecutor(1, 3, 10L, TimeUnit.SECONDS, ArrayBlockingQueue(16)) { r -> Thread(r, "yap-internet-direct").apply { isDaemon = true } }
    private val collector = ThreadPoolExecutor(1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(1)) { r -> Thread(r, "yap-internet-collect").apply { isDaemon = true } }
    /** Relay key to the elapsed time before which it is not posted again (Long.MAX_VALUE while posting). */
    private val holds = ConcurrentHashMap<String, Long>()
    private val failures = ConcurrentHashMap<String, Int>()
    private val collecting = AtomicBoolean(false)
    @Volatile private var lastCollectEnd = -1L
    @Volatile private var collectFailures = 0
    private val file get() = File(directory, "collected.json")
    private val asked = HashMap<String, Long>()
    private var loaded = false

    /** True while a post is running or waiting for a thread. */
    val busy: Boolean get() = inFlight.get() > 0

    /** A message was just queued by the person: starts the "send pressed to offered" timer. */
    fun noteQueued() { queuedAt = elapsed() }

    /** Posts one pending envelope unless it is already being posted or was posted a moment ago. */
    fun offer(envelope: ByteArray, key: String, contact: String = "") {
        if (!enabled()) return
        val now = elapsed()
        if (holds.size >= 4096) holds.values.removeAll { it < now }
        val held = holds[key]
        if (held != null && now < held) return
        holds[key] = Long.MAX_VALUE
        val pressed = queuedAt
        if (pressed >= 0) { queuedAt = -1; log("send pressed to offered: ${now - pressed} ms") }
        if (contact.isNotEmpty()) envelopeLabel(envelope)?.let { rememberLabel(contact, it) }
        if (inFlight.incrementAndGet() == 1) hold(true)
        try { poster.execute { try { post(envelope, key, contact, now) } finally { if (inFlight.decrementAndGet() == 0) hold(false) } } }
        catch (_: RejectedExecutionException) { holds.remove(key); if (inFlight.decrementAndGet() == 0) hold(false); return }
        if (contact.isNotEmpty()) {
            try {
                directing.execute {
                    // Duplicates are dropped by the endpoint, so a message may safely go both ways.
                    if (enabled() && direct(envelope, contact)) handedOver(key)
                }
            } catch (_: RejectedExecutionException) {}
        }
    }

    private fun hostsOf(array: JSONArray?): List<String> = if (array == null) emptyList() else (0 until array.length()).mapNotNull { array.optString(it).takeIf { h -> h.isNotEmpty() } }

    /**
     * Posts in the background and follows it: the wake-up goes as soon as the first relay has the
     * envelope, and it counts as stored when the second does (native carries on with the third).
     * Logs durations and counts only.
     */
    private fun post(envelope: ByteArray, key: String, contact: String, offeredAt: Long) {
        try {
            val started = elapsed()
            val path = directory.absolutePath
            val id = native("internet_post_start", JSONObject().put("path", path).put("bytes", encode(envelope))).getLong("id")
            fun waitFor(target: Int): JSONObject = native("internet_post_wait", JSONObject().put("path", path).put("id", id).put("target", target).put("wait_ms", POST_WAIT_MS))
                .also { if (!it.isNull("error")) throw IllegalStateException(it.optString("error")) }
            var data = waitFor(1)
            if (data.optInt("stored") >= 1 && contact.isNotEmpty()) {
                log("first relay stored it ${elapsed() - offeredAt} ms after the offer; sending the wake-up")
                afterStored(contact)
            }
            if (data.optInt("stored") < 2 && !data.optBoolean("finished")) data = waitFor(2)
            val count = data.optInt("stored")
            log("post timing: thread wait ${started - offeredAt} ms, tor ready ${data.optLong("ready_ms")} ms, first relay ${data.optLong("first_ms")} ms, second relay ${data.optLong("second_ms")} ms, offer to now ${elapsed() - offeredAt} ms")
            InternetActivity.notePost(count, data.optInt("tried"), wall())
            InternetActivity.noteRelayHosts(hostsOf(data.optJSONArray("stored_hosts")), wall())
            if (count >= 2) {
                failures.remove(key)
                holds[key] = elapsed() + 600_000
                log("posted an envelope, stored by $count relays")
                stored(key)
            } else {
                val n = failures.merge(key, 1, Int::plus) ?: 1
                holds[key] = elapsed() + backoff(n)
                log("post stored by only $count of ${data.optInt("tried")} relays; will retry")
            }
        } catch (error: Exception) {
            val n = failures.merge(key, 1, Int::plus) ?: 1
            holds[key] = elapsed() + backoff(n)
            log("post failed: ${error.message.orEmpty().take(100)}")
        }
    }

    private fun backoff(failures: Int): Long = (60_000L shl (failures - 1).coerceIn(0, 4)).coerceAtMost(900_000)

    /** Called every few seconds on the messaging worker: starts a collection when one is due (at once with [now]). */
    fun tick(now: Boolean = false, wokenAt: Long = -1L) {
        if (!enabled()) return
        val now_ = elapsed()
        val interval = if (foreground()) 30_000L else 900_000L
        val wait = if (collectFailures == 0) interval else maxOf(interval, backoff(collectFailures))
        if (!now && lastCollectEnd >= 0 && now_ - lastCollectEnd < wait) return
        if (!collecting.compareAndSet(false, true)) return
        val asks = try {
            val nowMs = wall()
            ensureLoaded()
            val wanted = expected(nowMs - 26 * HOUR_MS, nowMs + HOUR_MS)
            val live = wanted.map { it.label }.toSet()
            synchronized(asked) { asked.keys.retainAll(live); chooseAsks(wanted, nowMs, HashMap(asked)) }
        } catch (error: Exception) { collecting.set(false); throw error }
        if (asks.isEmpty()) { lastCollectEnd = elapsed(); collecting.set(false); return }
        try { collector.execute { try { collect(asks, wokenAt) } finally { lastCollectEnd = elapsed(); collecting.set(false) } } }
        catch (_: RejectedExecutionException) { collecting.set(false) }
    }

    /**
     * The hot labels (this hour, and the next or last near a boundary) go first, two to a request
     * and up to four requests at once, each delivering its envelopes as soon as it returns; the
     * cold labels follow in larger requests, also side by side. Each label still has its own Tor
     * circuit and the same relays (native decides both). [wokenAt] is when a wake-up arrived, for
     * the timing lines.
     */
    private fun collect(asks: List<LabelAsk>, wokenAt: Long) {
        val answered = AtomicInteger()
        val delivered = AtomicInteger()
        val errors = AtomicInteger()
        val firstSeen = AtomicBoolean(false)
        val started = elapsed()
        val bestAnswered = AtomicInteger()
        val returned = AtomicInteger()
        fun chunk(items: List<LabelAsk>) {
            if (!enabled()) return
            try {
                val startedAt = wall() / 1000
                val labels = JSONArray().also { list -> items.forEach { list.put(JSONObject().put("label", it.label).put("since", it.since)) } }
                val data = native("internet_collect", JSONObject().put("path", directory.absolutePath).put("labels", labels))
                val envelopes = data.optJSONArray("envelopes") ?: JSONArray()
                returned.incrementAndGet()
                data.optJSONArray("results")?.let { rs -> for (i in 0 until rs.length()) {
                    bestAnswered.accumulateAndGet(rs.getJSONObject(i).optInt("answered"), ::maxOf)
                    InternetActivity.noteRelayHosts(hostsOf(rs.getJSONObject(i).optJSONArray("answered_hosts")), wall())
                } }
                var queued = true
                for (i in 0 until envelopes.length().coerceAtMost(200)) {
                    if (!deliver(decodeToken(envelopes.getString(i)))) { queued = false; break }
                    delivered.incrementAndGet()
                    if (wokenAt >= 0 && firstSeen.compareAndSet(false, true)) log("woken to first envelope delivered: ${elapsed() - wokenAt} ms")
                }
                // A label counts as asked only when a relay answered and every envelope got in.
                if (queued) {
                    val results = data.optJSONArray("results") ?: JSONArray()
                    for (i in 0 until results.length()) {
                        val r = results.getJSONObject(i)
                        if (r.optInt("answered") > 0) { answered.incrementAndGet(); synchronized(asked) { asked[r.getString("label")] = startedAt } }
                    }
                }
            } catch (error: Exception) {
                errors.incrementAndGet()
                log("collect request failed: ${error.message.orEmpty().take(100)}")
            }
        }
        fun round(chunks: List<List<LabelAsk>>) {
            val running = chunks.map { items -> try { chunkPool.submit { chunk(items) } } catch (_: RejectedExecutionException) { null } }
            running.forEach { runCatching { it?.get() } }
        }
        val hot = asks.filter { it.hot }
        round(hot.chunked(2))
        if (hot.isNotEmpty()) log("hot labels (${hot.size}) done in ${elapsed() - started} ms" + if (wokenAt >= 0) ", ${elapsed() - wokenAt} ms after the wake-up" else "")
        round(asks.filter { !it.hot }.chunked(6))
        if (returned.get() > 0) InternetActivity.noteCollect(bestAnswered.get(), wall())
        collectFailures = if (answered.get() > 0) 0 else collectFailures + 1
        save()
        log("collected: ${answered.get()} of ${asks.size} labels answered, ${delivered.get()} envelopes, ${elapsed() - started} ms" + if (wokenAt >= 0) "; woken to round finished: ${elapsed() - wokenAt} ms" else "")
    }

    private fun ensureLoaded() {
        if (loaded) return
        loaded = true
        runCatching {
            val json = JSONObject(file.readText())
            json.keys().forEach { asked[it] = json.getLong(it) }
        }
    }

    private fun save() = runCatching {
        directory.mkdirs()
        val json = JSONObject()
        synchronized(asked) { asked.forEach { (label, time) -> json.put(label, time) } }
        file.writeText(json.toString())
    }

    /**
     * Starts Tor in the background if it is not running, so a send never waits for it. Safe to call
     * often: it does nothing once Tor is ready, while it is starting, or for a minute after a failure.
     */
    fun keepReady() {
        if (!enabled() || torReady || elapsed() < torRetryAt) return
        if (!torStarting.compareAndSet(false, true)) return
        InternetActivity.noteTor(TorState.Starting)
        try {
            warmer.execute {
                try {
                    val data = native("internet_ready", JSONObject().put("path", directory.absolutePath))
                    if (data.optBoolean("ready")) { torReady = true; InternetActivity.noteTor(TorState.Ready); log("tor is ready (${data.optLong("ms")} ms to start)") }
                    else { torRetryAt = elapsed() + 60_000; InternetActivity.noteTor(TorState.Idle); log("tor was not ready: ${data.optString("reason").take(60)}") }
                } catch (error: Exception) {
                    torRetryAt = elapsed() + 60_000
                    InternetActivity.noteTor(TorState.Idle)
                    log("tor start failed: ${error.message.orEmpty().take(60)}")
                } finally { torStarting.set(false) }
            }
        } catch (_: RejectedExecutionException) { torStarting.set(false); InternetActivity.noteTor(TorState.Idle) }
    }

    private fun rememberLabel(contact: String, label: Pair<String, Long>) = synchronized(labels) {
        labels.remove(contact)
        labels[contact] = label
        while (labels.size > 64) labels.remove(labels.keys.first())
    }

    /**
     * Opens the relay connections a message to this friend would use right now, so the post goes out
     * on ready connections. Only possible once a message to them has gone out this hour (that is how
     * the current sending label is known), and at most once every 45 seconds per label. The
     * connections close after about a minute unused.
     */
    fun warmFor(contact: String) {
        if (!enabled()) return
        val (label, hour) = synchronized(labels) { labels[contact] } ?: return
        warm(listOf(label), hour)
    }

    /** As [warmFor] for the two friends written to most recently (when Yap comes to the foreground). */
    fun warmRecent() {
        if (!enabled()) return
        val recent = synchronized(labels) { labels.values.toList().takeLast(2) }
        recent.groupBy { it.second }.forEach { (hour, items) -> warm(items.map { it.first }, hour) }
    }

    private fun warm(wanted: List<String>, hour: Long) {
        if (hour != wall() / HOUR_MS) return
        val now = elapsed()
        val fresh = synchronized(warmedAt) {
            if (warmedAt.size > 64) warmedAt.values.removeAll { now - it > 45_000 }
            wanted.distinct().filter { l -> (warmedAt[l]?.let { now - it >= 45_000 } ?: true).also { ok -> if (ok) warmedAt[l] = now } }
        }
        if (fresh.isEmpty()) return
        try {
            warmer.execute {
                try {
                    val list = JSONArray().also { a -> fresh.forEach { a.put(it) } }
                    val data = native("internet_warm", JSONObject().put("path", directory.absolutePath).put("labels", list))
                    log("warmed ${data.optInt("opened")} relay connections for ${fresh.size} chat(s) in ${data.optLong("ms")} ms")
                } catch (error: Exception) { log("warming failed: ${error.message.orEmpty().take(60)}") }
            }
        } catch (_: RejectedExecutionException) {}
    }

    fun close() { poster.shutdownNow(); directing.shutdownNow(); collector.shutdownNow(); warmer.shutdownNow(); chunkPool.shutdownNow() }
}

/** Longest one wait for a relay answer lasts (native also limits the whole post to four minutes). */
private const val POST_WAIT_MS = 250_000L

/**
 * The destination label (32 hex characters) and the hour it was made in, read from a sealed
 * envelope's header (bytes 22 to 38 and 54 to 62). Null when the envelope is too short.
 */
internal fun envelopeLabel(raw: ByteArray): Pair<String, Long>? {
    if (raw.size < 75) return null
    val label = raw.copyOfRange(22, 38).joinToString("") { "%02x".format(it.toInt() and 0xff) }
    val created = java.nio.ByteBuffer.wrap(raw, 54, 8).long
    return label to created / HOUR_MS
}

/** Keeps the processor awake while posts are in flight (for up to four minutes), so closing Yap right after sending does not stall the message. */
internal class PostWakeLock(private val context: android.content.Context) : (Boolean) -> Unit {
    private val lock by lazy {
        context.getSystemService(android.os.PowerManager::class.java)
            ?.newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "yap:post")?.apply { setReferenceCounted(false) }
    }
    override fun invoke(on: Boolean) {
        runCatching { if (on) lock?.acquire(240_000L) else lock?.takeIf { it.isHeld }?.release() }
    }
}

/** One internet operation in native code; throws with the native error text when it fails. */
internal fun nativeInternetCall(operation: String, args: JSONObject): JSONObject {
    val request = JSONObject().put("op", operation).put("args", args)
    // A library that cannot load is an Error, which the callers (background threads that catch Exception) would let kill the app.
    val raw = try { NativeBridge.execute(request.toString(), System.currentTimeMillis()) }
    catch (error: LinkageError) { throw IllegalStateException("native library unavailable (${error.javaClass.simpleName})") }
    val result = JSONObject(raw)
    check(result.optBoolean("ok")) { result.optString("error", "Native operation rejected") }
    return result.optJSONObject("data") ?: JSONObject()
}
