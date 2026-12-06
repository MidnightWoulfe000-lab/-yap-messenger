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

/** An hourly label this phone should collect (32 hex characters) and the hour it belongs to. */
internal data class WantedLabel(val label: String, val hour: Long)

/** One request to the relays: a label and the time (seconds) to ask from. */
internal data class LabelAsk(val label: String, val since: Long)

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
        (if (isHot) hot else cold).add(LabelAsk(w.label, since))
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
) {
    private val poster = ThreadPoolExecutor(1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(64)) { r -> Thread(r, "yap-internet-post").apply { isDaemon = true } }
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

    /** Posts one pending envelope unless it is already being posted or was posted a moment ago. */
    fun offer(envelope: ByteArray, key: String, contact: String = "") {
        if (!enabled()) return
        val now = elapsed()
        if (holds.size >= 4096) holds.values.removeAll { it < now }
        val hold = holds[key]
        if (hold != null && now < hold) return
        holds[key] = Long.MAX_VALUE
        try { poster.execute { post(envelope, key, contact) } } catch (_: RejectedExecutionException) { holds.remove(key); return }
        if (contact.isNotEmpty()) {
            try {
                directing.execute {
                    // Duplicates are dropped by the endpoint, so a message may safely go both ways.
                    if (enabled() && direct(envelope, contact)) handedOver(key)
                }
            } catch (_: RejectedExecutionException) {}
        }
    }

    private fun post(envelope: ByteArray, key: String, contact: String) {
        try {
            val data = native("internet_post", JSONObject().put("path", directory.absolutePath).put("bytes", encode(envelope)))
            val count = data.optInt("stored")
            if (count >= 2) {
                failures.remove(key)
                holds[key] = elapsed() + 600_000
                log("posted an envelope, stored by $count relays")
                stored(key)
                if (contact.isNotEmpty()) afterStored(contact)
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
    fun tick(now: Boolean = false) {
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
        try { collector.execute { try { collect(asks) } finally { lastCollectEnd = elapsed(); collecting.set(false) } } }
        catch (_: RejectedExecutionException) { collecting.set(false) }
    }

    private fun collect(asks: List<LabelAsk>) {
        var answered = 0
        var delivered = 0
        try {
            for (chunk in asks.chunked(8)) {
                if (!enabled()) return
                val startedAt = wall() / 1000
                val labels = JSONArray().also { list -> chunk.forEach { list.put(JSONObject().put("label", it.label).put("since", it.since)) } }
                val data = native("internet_collect", JSONObject().put("path", directory.absolutePath).put("labels", labels))
                val envelopes = data.optJSONArray("envelopes") ?: JSONArray()
                var queued = true
                for (i in 0 until envelopes.length().coerceAtMost(200)) {
                    if (!deliver(decodeToken(envelopes.getString(i)))) { queued = false; break }
                    delivered++
                }
                // A label counts as asked only when a relay answered and every envelope got in.
                if (queued) {
                    val results = data.optJSONArray("results") ?: JSONArray()
                    for (i in 0 until results.length()) {
                        val r = results.getJSONObject(i)
                        if (r.optInt("answered") > 0) { answered++; synchronized(asked) { asked[r.getString("label")] = startedAt } }
                    }
                }
            }
            collectFailures = if (answered > 0) 0 else collectFailures + 1
            save()
            log("collected: $answered of ${asks.size} labels answered, $delivered envelopes")
        } catch (error: Exception) {
            collectFailures++
            log("collect failed: ${error.message.orEmpty().take(100)}")
        }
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

    fun close() { poster.shutdownNow(); directing.shutdownNow(); collector.shutdownNow() }
}

/** One internet operation in native code; throws with the native error text when it fails. */
internal fun nativeInternetCall(operation: String, args: JSONObject): JSONObject {
    val request = JSONObject().put("op", operation).put("args", args)
    val result = JSONObject(NativeBridge.execute(request.toString(), System.currentTimeMillis()))
    check(result.optBoolean("ok")) { result.optString("error", "Native operation rejected") }
    return result.optJSONObject("data") ?: JSONObject()
}
