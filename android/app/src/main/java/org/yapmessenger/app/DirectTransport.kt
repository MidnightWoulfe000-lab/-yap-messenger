package org.yapmessenger.app

import android.os.SystemClock
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.ZoneOffset
import java.time.temporal.IsoFields
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** What a friend paired in person has told this phone: a wake-up address and an onion address for one ISO week. */
internal data class FriendEndpoint(val push: String?, val onion: String?, val onionWeek: String?)

/** The ISO week of a time, in UTC, as "2026-W49". Onion addresses are made for one of these. */
internal fun isoWeek(ms: Long): String {
    val day = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC).toLocalDate()
    return "%04d-W%02d".format(day.get(IsoFields.WEEK_BASED_YEAR), day.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR))
}

/** The name Arti keeps this week's onion keys under: a new week or a new generation is a new address. */
internal fun onionNickname(week: String, generation: Int): String = "yap-" + week.replace("-W", "w") + "-g" + generation

/**
 * Direct, phone to phone through Tor, and wake-ups (docs/proposals/internet-v2-stage2.md, sections 2 and 3).
 *
 * Receiving: while [maintain] is told to host, an onion service runs in native code and envelopes
 * it receives are handed to [receive] (which is the endpoint's `receive`); the sending phone is told
 * "taken" only when that succeeds. Sending: [send] hands an envelope straight to a friend whose
 * onion address was made this week; [wake] sends the friend an empty push through Tor. Both never
 * throw and never block the main thread. Logged lines say what happened, never addresses.
 */
internal class DirectTransport(
    private val directory: File,
    private val enabled: () -> Boolean,
    private val friends: () -> Map<String, FriendEndpoint>,
    private val generation: () -> Int,
    /** Tells the endpoint this phone's onion address and week, so friends are told (empty address clears it). */
    private val announce: (address: String, week: String) -> Unit,
    /** The endpoint's `receive` for an envelope that came in directly: true when it was taken into custody (or already held). */
    private val receive: (ByteArray) -> Boolean,
    private val log: (String) -> Unit = { MeshLog.i("direct: $it") },
    private val encode: (ByteArray) -> String = ::encodeToken,
    private val native: (String, JSONObject) -> JSONObject = ::nativeInternetCall,
    private val wall: () -> Long = System::currentTimeMillis,
    private val elapsed: () -> Long = SystemClock::elapsedRealtime,
) {
    private val hostThread = Executors.newSingleThreadExecutor { r -> Thread(r, "yap-onion-host").apply { isDaemon = true } }
    private val pushThread = Executors.newSingleThreadExecutor { r -> Thread(r, "yap-push").apply { isDaemon = true } }
    private val starting = AtomicBoolean(false)
    private val pulling = AtomicBoolean(false)
    @Volatile private var hosting: String? = null
    @Volatile private var startFailedAt = -1L
    private val lastPush = ConcurrentHashMap<String, Long>()
    private val directFailedUntil = ConcurrentHashMap<String, Long>()
    private val path get() = directory.absolutePath

    /** Called every few seconds. Hosts while `wanted` and the setting is on; stops otherwise. */
    fun maintain(wanted: Boolean) {
        if (!wanted || !enabled()) { if (hosting != null) stop(); return }
        val nickname = onionNickname(isoWeek(wall()), generation())
        if (hosting == nickname || starting.get()) return
        if (startFailedAt >= 0 && elapsed() - startFailedAt < 60_000) return
        if (!starting.compareAndSet(false, true)) return
        val week = isoWeek(wall())
        try {
            hostThread.execute {
                try {
                    val address = native("internet_onion_start", JSONObject().put("path", path).put("nickname", nickname)).getString("address")
                    hosting = nickname
                    startFailedAt = -1
                    announce(address, week)
                    log("onion service running")
                    startPulling()
                } catch (error: Exception) {
                    startFailedAt = elapsed()
                    log("onion service did not start: ${error.message.orEmpty().take(100)}")
                } finally { starting.set(false) }
            }
        } catch (_: java.util.concurrent.RejectedExecutionException) { starting.set(false) }
    }

    /** Stops hosting. Friends keep the address (it stays good for the week) but cannot reach it until hosting starts again. */
    fun stop() {
        if (hosting == null) return
        hosting = null
        hostThread.execute { runCatching { native("internet_onion_stop", JSONObject().put("path", path)) }; log("onion service stopped") }
    }

    /** The setting was turned off: friends are told to forget the address, and hosting stops. */
    fun forget() {
        stop()
        announce("", "")
    }

    private fun startPulling() {
        if (!pulling.compareAndSet(false, true)) return
        Thread({
            try {
                while (hosting != null) {
                    val data = try { native("internet_onion_pull", JSONObject().put("path", path).put("wait_ms", 2000)) }
                    catch (_: Exception) { Thread.sleep(2000); continue }
                    val list = data.optJSONArray("envelopes") ?: continue
                    for (i in 0 until list.length()) {
                        val item = list.getJSONObject(i)
                        val taken = try { receive(decodeToken(item.getString("bytes"))) } catch (_: Exception) { false }
                        runCatching { native("internet_onion_verdict", JSONObject().put("path", path).put("id", item.getLong("id")).put("taken", taken)) }
                        log(if (taken) "took an envelope handed over directly" else "refused an envelope handed over directly")
                    }
                }
            } finally { pulling.set(false) }
        }, "yap-onion-pull").apply { isDaemon = true }.start()
    }

    /**
     * Hands one envelope directly to the friend it is for, when their onion address is known and
     * was made this week. True when they took it. A failure is remembered for ten minutes, so an
     * offline friend costs one short wait, not one per message.
     */
    fun send(envelope: ByteArray, contact: String): Boolean {
        if (!enabled() || contact.isEmpty()) return false
        val friend = friends()[contact] ?: return false
        val address = friend.onion ?: return false
        if (friend.onionWeek != isoWeek(wall())) return false
        val now = elapsed()
        if ((directFailedUntil[contact] ?: 0L) > now) return false
        return try {
            val data = native("internet_direct_send", JSONObject().put("path", path).put("address", address).put("bytes", encode(envelope)))
            if (data.optBoolean("taken")) { directFailedUntil.remove(contact); log("an envelope was taken directly"); true }
            else { directFailedUntil[contact] = elapsed() + 600_000; log("direct hand-over did not work; using the relays"); false }
        } catch (error: Exception) {
            directFailedUntil[contact] = elapsed() + 600_000
            log("direct hand-over failed: ${error.message.orEmpty().take(80)}")
            false
        }
    }

    /** Wakes the friend's phone with an empty push through Tor: at most once every 30 seconds per friend. */
    fun wake(contact: String) {
        val url = friends()[contact]?.push ?: return
        val now = elapsed()
        if (lastPush.size >= 512) lastPush.values.removeAll { now - it > 30_000 }
        val last = lastPush[contact]
        if (last != null && now - last < 30_000) return
        lastPush[contact] = now
        try {
            pushThread.execute {
                try {
                    val status = native("internet_push", JSONObject().put("path", path).put("url", url)).optInt("status")
                    log("wake-up sent, status $status")
                } catch (error: Exception) { log("wake-up failed: ${error.message.orEmpty().take(80)}") }
            }
        } catch (_: java.util.concurrent.RejectedExecutionException) {}
    }

    fun close() { hosting = null; hostThread.shutdownNow(); pushThread.shutdownNow() }
}
