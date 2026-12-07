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

    /**
     * True while a post is running or waiting for a thread, or while the live window is open, so the
     * pump keeps running and the process is kept going for it. Reading this also notices Yap going to
     * the background and closes an expired window, because nothing else runs once Yap is closed.
     */
    val busy: Boolean get() = inFlight.get() > 0 || keepLiveWindow()

    /** A message was just queued by the person: starts the "send pressed to offered" timer and the live window. */
    fun noteQueued() { val now = elapsed(); queuedAt = now; window.noteSend(now) }

    // ---- Live subscriptions: see docs/proposals/internet-v2-stage2.md, "Live subscriptions" ----
    private val window = LiveWindow()
    private val holders = AtomicInteger(0)
    private val liveThread = ThreadPoolExecutor(1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(1)) { r -> Thread(r, "yap-internet-live").apply { isDaemon = true } }
    /** Which run of the live thread is current; changing it ends the older one. */
    private val liveGeneration = AtomicInteger(0)
    private val liveRunning = AtomicBoolean(false)
    @Volatile private var liveId = -1L
    @Volatile private var liveRetryAt = 0L
    @Volatile private var liveLabelsAt = -1L
    private var liveSet: Set<String> = emptySet()
    /** When the last wake-up arrived (elapsed) and no envelope has been delivered since; -1 when none waits. */
    private val wokenPending = java.util.concurrent.atomic.AtomicLong(-1L)

    private fun holdOn() { if (holders.incrementAndGet() == 1) hold(true) }
    private fun holdOff() { if (holders.decrementAndGet() == 0) hold(false) }

    /** Keeps an open window going (or closes it) without opening one. True while it is open. */
    private fun keepLiveWindow(): Boolean {
        if (!enabled()) { if (window.close()) stopLive(); return false }
        if (window.update(elapsed(), foreground(), allowOpen = false) == LiveChange.Closed) stopLive()
        return window.isOpen
    }

    /** Called with each envelope handed to the endpoint: logs the first after a wake-up and extends the window. */
    private fun noteDelivered() {
        window.noteEnvelope(elapsed())
        val woken = wokenPending.getAndSet(-1L)
        if (woken >= 0) log("woken to first envelope delivered: ${elapsed() - woken} ms")
    }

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
        if (inFlight.incrementAndGet() == 1) holdOn()
        try { poster.execute { try { post(envelope, key, contact, now) } finally { if (inFlight.decrementAndGet() == 0) holdOff() } } }
        catch (_: RejectedExecutionException) { holds.remove(key); if (inFlight.decrementAndGet() == 0) holdOff(); return }
        if (contact.isNotEmpty()) {
            try {
                directing.execute {
                    // Duplicates are dropped by the endpoint, so a message may safely go both ways.
                    if (enabled() && direct(envelope, contact)) handedOver(key)
                }
            } catch (_: RejectedExecutionException) {}
        }
    }

    private val refusalLog = RefusalLog()
    private val seenRefused = HashMap<String, Long>()
    @Volatile private var healthAt = -1L

    /** Logs a relay's refusal to the nearby log, once per relay and kind in ten minutes. Never a label or content. */
    private fun noteRefusal(host: String, kind: String) {
        if (host.isEmpty() || kind.isEmpty()) return
        if (refusalLog.shouldLog(host, kind, elapsed())) log("$host refused: $kind")
    }

    /**
     * Reads what native has seen of each relay (memory only, no network) for the Relays page, and logs
     * refusals native saw while collecting or listening. At most every five seconds.
     */
    private fun refreshHealth() {
        if (!enabled()) return
        val now = elapsed()
        if (healthAt >= 0 && now - healthAt < 5_000) return
        healthAt = now
        val list = try { parseRelayHealth(native("internet_relay_health", JSONObject().put("path", directory.absolutePath)).optJSONArray("relays")) } catch (_: Exception) { return }
        InternetActivity.noteRelayHealth(list)
        synchronized(seenRefused) {
            for (h in list) {
                val before = seenRefused.put(h.host, h.refused) ?: 0L
                if (h.refused > before) refusalKind(h.lastReason)?.let { noteRefusal(h.host, it) }
            }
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
            data.optJSONArray("refused")?.let { list -> for (i in 0 until list.length()) {
                val item = list.optJSONObject(i) ?: continue
                noteRefusal(item.optString("host"), item.optString("kind"))
            } }
            refreshHealth()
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

    /**
     * Called every few seconds on the messaging worker. Keeps the live window and its subscriptions
     * up to date, and starts a catch-up collection when one is due. A wake-up ([now]) starts a
     * catch-up at once only when no live window was open: open subscriptions see a new message
     * themselves, and a wake-up never waits for a running collection.
     */
    fun tick(now: Boolean = false, wokenAt: Long = -1L) {
        if (!enabled()) { if (window.close()) stopLive(); return }
        val now_ = elapsed()
        if (healthAt < 0 || now_ - healthAt >= 30_000) refreshHealth() // refusals seen by the live requests
        probeOnions() // does nothing unless a relay's onion probe is due
        if (wokenAt >= 0) { window.noteWake(now_); wokenPending.set(wokenAt) }
        var openedNow = false
        when (window.update(now_, foreground())) {
            LiveChange.Opened -> openedNow = true
            LiveChange.Closed -> stopLive()
            LiveChange.None -> {}
        }
        val liveOpen = window.isOpen
        if (liveOpen && !foreground()) hold(true) // refreshes the wake lock's timeout while the window is open
        if (openedNow) {
            // The window has just opened: subscribe to every hot label now, and catch up beside it.
            val asks = try { currentAsks() } catch (error: Exception) { liveLabelsAt = -1; throw error }
            startLive(asks, now_)
            catchUp(asks, wokenAt)
            return
        }
        if (liveOpen) syncLive(now_)
        val interval = if (liveOpen) 300_000L else if (foreground()) 30_000L else 900_000L
        val wait = if (collectFailures == 0) interval else maxOf(interval, backoff(collectFailures))
        val force = now && !liveOpen
        if (!force && lastCollectEnd >= 0 && now_ - lastCollectEnd < wait) return
        if (collecting.get()) return
        catchUp(currentAsks(), wokenAt)
    }

    /** What to ask for now: the labels the endpoint expects, chosen by [chooseAsks]. */
    private fun currentAsks(): List<LabelAsk> {
        val nowMs = wall()
        ensureLoaded()
        val wanted = expected(nowMs - 26 * HOUR_MS, nowMs + HOUR_MS)
        val live = wanted.map { it.label }.toSet()
        return synchronized(asked) { asked.keys.retainAll(live); chooseAsks(wanted, nowMs, HashMap(asked)) }
    }

    /** The catch-up collection, on its own thread; skipped when one is already running. */
    private fun catchUp(asks: List<LabelAsk>, wokenAt: Long) {
        if (!collecting.compareAndSet(false, true)) return
        if (asks.isEmpty()) { lastCollectEnd = elapsed(); collecting.set(false); return }
        try { collector.execute { try { collect(asks, wokenAt) } finally { lastCollectEnd = elapsed(); collecting.set(false) } } }
        catch (_: RejectedExecutionException) { collecting.set(false) }
    }

    // ---- Live subscriptions ----

    /** The labels worth holding a live request for: the hot ones, which are where a new message can appear. */
    private fun liveAsks(asks: List<LabelAsk>): List<LabelAsk> = asks.filter { it.hot }.take(LIVE_LABELS)

    /** Starts the poll thread (if it is not running) with these labels. */
    private fun startLive(asks: List<LabelAsk>, now_: Long) {
        if (liveRunning.get() || now_ < liveRetryAt) return
        val labels = liveAsks(asks)
        if (labels.isEmpty()) return
        val generation = liveGeneration.incrementAndGet()
        liveSet = labels.map { it.label }.toSet()
        liveLabelsAt = now_
        if (!liveRunning.compareAndSet(false, true)) return
        holdOn()
        try { liveThread.execute { try { runLive(generation, labels) } finally { liveRunning.set(false); holdOff() } } }
        catch (_: RejectedExecutionException) { liveRunning.set(false); holdOff() }
    }

    /** Restarts a live subscription that ended, and every 30 seconds follows the hot labels (hour changes, new friends). */
    private fun syncLive(now_: Long) {
        if (!liveRunning.get()) {
            if (now_ >= liveRetryAt) startLive(currentAsks(), now_)
            return
        }
        if (now_ - liveLabelsAt < 30_000) return
        liveLabelsAt = now_
        val labels = liveAsks(currentAsks())
        val set = labels.map { it.label }.toSet()
        if (set == liveSet || liveId < 0) return
        liveSet = set
        val id = liveId
        val list = JSONArray().also { a -> labels.forEach { a.put(JSONObject().put("label", it.label).put("since", it.since)) } }
        try { warmer.execute { runCatching { native("internet_live_update", JSONObject().put("path", directory.absolutePath).put("id", id).put("labels", list)) } } }
        catch (_: RejectedExecutionException) {}
    }

    private fun stopLive() {
        liveGeneration.incrementAndGet()
        liveSet = emptySet()
        val id = liveId
        if (id < 0) return
        try { warmer.execute { runCatching { native("internet_live_stop", JSONObject().put("path", directory.absolutePath).put("id", id)) } } }
        catch (_: RejectedExecutionException) {}
    }

    /**
     * Opens the subscriptions, then hands each envelope to [deliver] the moment native has one. Ends
     * when the generation changes (the window closed), on repeated failures, or when native says the
     * subscription is closed; after a failure the next tick may restart it once 15 seconds have passed.
     */
    private fun runLive(generation: Int, labels: List<LabelAsk>) {
        val path = directory.absolutePath
        var id = -1L
        var failures = 0
        try {
            val list = JSONArray().also { a -> labels.forEach { a.put(JSONObject().put("label", it.label).put("since", it.since)) } }
            id = native("internet_live_start", JSONObject().put("path", path).put("labels", list)).getLong("id")
            liveId = id
            log("live: subscribed to ${labels.size} labels")
            var best = 0
            while (generation == liveGeneration.get() && enabled()) {
                val data = try { native("internet_live_poll", JSONObject().put("path", path).put("id", id).put("wait_ms", LIVE_POLL_MS)) }
                catch (error: Exception) {
                    if (++failures >= 3) { log("live: stopped: ${error.message.orEmpty().take(100)}"); liveRetryAt = elapsed() + 15_000; return }
                    Thread.sleep(1_000); continue
                }
                failures = 0
                val hosts = LinkedHashSet<String>()
                data.optJSONArray("results")?.let { rs -> for (i in 0 until rs.length()) hosts.addAll(hostsOf(rs.getJSONObject(i).optJSONArray("answered_hosts"))) }
                if (hosts.isNotEmpty()) { InternetActivity.noteRelayHosts(hosts, wall()); if (hosts.size != best) { best = hosts.size; InternetActivity.noteCollect(hosts.size, wall()) } }
                val envelopes = data.optJSONArray("envelopes") ?: JSONArray()
                var delivered = 0
                for (i in 0 until envelopes.length().coerceAtMost(500)) {
                    // One that cannot be queued is found again by the catch-up collection.
                    if (deliver(decodeToken(envelopes.getString(i)))) { delivered++; noteDelivered() }
                }
                if (envelopes.length() > 0) log("live: $delivered envelopes from ${hosts.joinToString(", ").ifEmpty { "relays" }}")
                if (!data.optBoolean("open", true)) break
            }
        } catch (error: Exception) {
            log("live failed: ${error.message.orEmpty().take(100)}")
            liveRetryAt = elapsed() + 15_000
        } finally {
            if (id >= 0) { runCatching { native("internet_live_stop", JSONObject().put("path", path).put("id", id)) }; if (liveId == id) liveId = -1 }
        }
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
                    noteDelivered()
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
        refreshHealth()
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
                    if (data.optBoolean("ready")) { torReady = true; InternetActivity.noteTor(TorState.Ready); log("tor is ready (${data.optLong("ms")} ms to start)"); probeOnions() }
                    else { torRetryAt = elapsed() + 60_000; InternetActivity.noteTor(TorState.Idle); log("tor was not ready: ${data.optString("reason").take(60)}") }
                } catch (error: Exception) {
                    torRetryAt = elapsed() + 60_000
                    InternetActivity.noteTor(TorState.Idle)
                    log("tor start failed: ${error.message.orEmpty().take(60)}")
                } finally { torStarting.set(false) }
            }
        } catch (_: RejectedExecutionException) { torStarting.set(false); InternetActivity.noteTor(TorState.Idle) }
    }

    private val probing = AtomicBoolean(false)
    @Volatile private var probeAt = -1L

    /**
     * Tries the onion address of relays that list one, in the background (never in a send). Native
     * probes each relay at most once per back-off period, so each result here is logged once per
     * back-off. Real traffic keeps using clearnet until a probe has completed a handshake.
     */
    private fun probeOnions() {
        if (!enabled() || !torReady) return
        val now = elapsed()
        if (probeAt >= 0 && now - probeAt < 60_000) return
        if (!probing.compareAndSet(false, true)) return
        probeAt = now
        try {
            warmer.execute {
                try {
                    val list = native("internet_onion_probe", JSONObject().put("path", directory.absolutePath)).optJSONArray("probed")
                    if (list != null) for (i in 0 until list.length()) {
                        val item = list.optJSONObject(i) ?: continue
                        val scheme = if (item.isNull("scheme")) "" else item.optString("scheme")
                        log(onionProbeLine(item.optString("host"), scheme))
                    }
                } catch (error: Exception) {
                    log("onion probe failed: ${error.message.orEmpty().take(60)}")
                } finally { probing.set(false) }
            }
        } catch (_: RejectedExecutionException) { probing.set(false) }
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

    fun close() { liveGeneration.incrementAndGet(); liveThread.shutdownNow(); poster.shutdownNow(); directing.shutdownNow(); collector.shutdownNow(); warmer.shutdownNow(); chunkPool.shutdownNow() }
}

/** Labels held open live at once, and how long one live poll waits for an envelope. */
private const val LIVE_LABELS = 32
private const val LIVE_POLL_MS = 5_000L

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
