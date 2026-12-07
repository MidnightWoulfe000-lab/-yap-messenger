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
    // Locale.ROOT: the endpoint only accepts ASCII digits, whatever language the phone is set to.
    return String.format(java.util.Locale.ROOT, "%04d-W%02d", day.get(IsoFields.WEEK_BASED_YEAR), day.get(IsoFields.WEEK_OF_WEEK_BASED_YEAR))
}

/** The name Arti keeps this week's onion keys under: a new week or a new generation is a new address. */
internal fun onionNickname(week: String, generation: Int): String = "yap-" + week.replace("-W", "w") + "-g" + generation

/** How the onion service is doing, for the Connections screen. */
internal enum class DirectPhase { Off, Starting, Ready, Failed }
internal data class DirectStatus(val phase: DirectPhase, val reason: String = "") {
    /** One plain line for the Connections screen. */
    val line: String get() = when (phase) {
        DirectPhase.Off -> "Direct: off"
        DirectPhase.Starting -> "Direct: starting\u2026"
        DirectPhase.Ready -> "Direct: ready \u2014 friends can reach this phone"
        DirectPhase.Failed -> "Direct: couldn\u2019t start" + if (reason.isNotEmpty()) " ($reason)" else ""
    }
}

/** A friend reached directly: [connectedNow] while a direct connection is open, else [minutesAgo] since the last hand-over. */
internal data class DirectReach(val contact: String, val connectedNow: Boolean, val minutesAgo: Int?) {
    /** What is known, in plain words: nothing about where the friend is or whether they are online beyond this. */
    val label: String get() = when {
        connectedNow -> "Connected now"
        minutesAgo == null -> "Reached directly"
        minutesAgo < 1 -> "Reached directly just now"
        minutesAgo == 1 -> "Reached directly 1 min ago"
        else -> "Reached directly $minutesAgo min ago"
    }
}

private const val REACH_WINDOW_MS = 3_600_000L

/**
 * What is really known about direct connections to friends, in memory only (never stored or sent).
 * A friend is "connected now" only while a connection this phone opened to them is open, and
 * otherwise listed only for an hour after a successful hand-over; after that they are not listed.
 */
internal class DirectPresence {
    private val connectedUntil = HashMap<String, Long>()
    private val reachedAt = HashMap<String, Long>()

    @Synchronized fun connected(contact: String, until: Long) { connectedUntil[contact] = until }
    @Synchronized fun reached(contact: String, at: Long) { reachedAt[contact] = at }
    @Synchronized fun clear() { connectedUntil.clear(); reachedAt.clear() }

    @Synchronized fun snapshot(now: Long): List<DirectReach> {
        connectedUntil.values.removeAll { it <= now }
        reachedAt.values.removeAll { now - it >= REACH_WINDOW_MS }
        return (connectedUntil.keys + reachedAt.keys).toSet().map { c ->
            DirectReach(c, connectedUntil.containsKey(c), reachedAt[c]?.let { ((now - it) / 60_000L).toInt() })
        }.sortedWith(compareByDescending<DirectReach> { it.connectedNow }.thenBy { it.minutesAgo ?: Int.MAX_VALUE }.thenBy { it.contact })
    }

    /** Friends handed an envelope successfully in the last hour. */
    @Synchronized fun reachedLastHour(now: Long): Int = reachedAt.values.count { now - it < REACH_WINDOW_MS }
}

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
    /** Something the screen shows changed (called from background threads). */
    private val changed: () -> Unit = {},
) {
    private val hostThread = Executors.newSingleThreadExecutor { r -> Thread(r, "yap-onion-host").apply { isDaemon = true } }
    private val pushThread = Executors.newSingleThreadExecutor { r -> Thread(r, "yap-push").apply { isDaemon = true } }
    private val starting = AtomicBoolean(false)
    private val pulling = AtomicBoolean(false)
    @Volatile private var hosting: String? = null
    @Volatile private var startFailedAt = -1L
    private val lastPush = ConcurrentHashMap<String, Long>()
    private val directFailedUntil = ConcurrentHashMap<String, Long>()
    private val warmThread = java.util.concurrent.ThreadPoolExecutor(1, 3, 10, java.util.concurrent.TimeUnit.SECONDS, java.util.concurrent.ArrayBlockingQueue(8)) { r -> Thread(r, "yap-direct-warm").apply { isDaemon = true } }
    private val lastWarm = ConcurrentHashMap<String, Long>()
    val presence = DirectPresence()
    @Volatile var status = DirectStatus(DirectPhase.Off)
        private set
    private fun setStatus(next: DirectStatus) { if (status != next) { status = next; changed() } }
    private val path get() = directory.absolutePath

    /** Called every few seconds. Hosts while `wanted` and the setting is on; stops otherwise. */
    fun maintain(wanted: Boolean) {
        if (!enabled()) { if (hosting != null) stop(); if (!starting.get()) setStatus(DirectStatus(DirectPhase.Off)); return }
        if (!wanted) { if (hosting != null) stop(); return }
        val nickname = onionNickname(isoWeek(wall()), generation())
        if (hosting == nickname || starting.get()) return
        if (startFailedAt >= 0 && elapsed() - startFailedAt < 60_000) return
        if (!starting.compareAndSet(false, true)) return
        val week = isoWeek(wall())
        setStatus(DirectStatus(DirectPhase.Starting))
        try {
            hostThread.execute {
                try {
                    val address = native("internet_onion_start", JSONObject().put("path", path).put("nickname", nickname)).getString("address")
                    hosting = nickname
                    startPulling()
                    // Friends are told the address only once Tor says the service is published, so their first try can work.
                    val began = elapsed()
                    var why = "not published yet"
                    var published = false
                    while (hosting == nickname && elapsed() - began < PUBLISH_LIMIT_MS) {
                        val result = native("internet_onion_wait", JSONObject().put("path", path).put("wait_ms", 20_000))
                        if (result.optBoolean("published")) { published = true; break }
                        why = result.optString("reason", why).take(60)
                        if (why.contains("broken") || why.contains("shut down")) break
                    }
                    if (hosting != nickname) return@execute
                    if (published) {
                        startFailedAt = -1
                        announce(address, week)
                        log("onion service published")
                        setStatus(DirectStatus(DirectPhase.Ready))
                    } else {
                        log("onion service not published ($why); will try again later")
                        hosting = null
                        runCatching { native("internet_onion_stop", JSONObject().put("path", path)) }
                        startFailedAt = elapsed()
                        setStatus(DirectStatus(DirectPhase.Failed, why))
                    }
                } catch (error: Exception) {
                    startFailedAt = elapsed()
                    log("onion service did not start: ${error.message.orEmpty().take(100)}")
                    setStatus(DirectStatus(DirectPhase.Failed, error.message.orEmpty().take(60)))
                } finally { starting.set(false) }
            }
        } catch (_: java.util.concurrent.RejectedExecutionException) { starting.set(false) }
    }

    /** Stops hosting. Friends keep the address (it stays good for the week) but cannot reach it until hosting starts again. */
    fun stop() {
        if (hosting == null) return
        hosting = null
        if (status.phase != DirectPhase.Failed) setStatus(DirectStatus(DirectPhase.Off))
        try { hostThread.execute { runCatching { native("internet_onion_stop", JSONObject().put("path", path)) }; log("onion service stopped") } }
        catch (_: java.util.concurrent.RejectedExecutionException) {}
    }

    /** The setting was turned off: friends are told to forget the address, and hosting stops. */
    fun forget() {
        stop()
        presence.clear()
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
                        // One malformed item must not end this thread (an uncaught exception here would close the app).
                        runCatching {
                            val item = list.getJSONObject(i)
                            val taken = try { receive(decodeToken(item.getString("bytes"))) } catch (_: Exception) { false }
                            runCatching { native("internet_onion_verdict", JSONObject().put("path", path).put("id", item.getLong("id")).put("taken", taken)) }
                            log(if (taken) "took an envelope handed over directly" else "refused an envelope handed over directly")
                        }
                    }
                }
            } finally { pulling.set(false) }
        }, "yap-onion-pull").apply { isDaemon = true }.start()
    }

    /**
     * Hands one envelope directly to the friend it is for, when their onion address is known and
     * was made this week. True when they took it. It may block for up to about 75 seconds (Tor
     * can be slow to connect), so callers run it on its own thread, beside the relay post. A
     * failure is remembered for two minutes, so an offline friend costs one wait, not one per message.
     */
    fun send(envelope: ByteArray, contact: String): Boolean {
        val address = reachableAddress(contact) ?: run { log("not sending directly: ${whyNotReachable(contact)}"); return false }
        return try {
            val data = native("internet_direct_send", JSONObject().put("path", path).put("address", address).put("bytes", encode(envelope)))
            if (data.optBoolean("taken")) {
                directFailedUntil.remove(contact)
                presence.reached(contact, elapsed())
                changed()
                log("an envelope was taken directly")
                true
            } else { failed(contact); log("direct hand-over did not work (${data.optString("reason").take(40)}); using the relays"); false }
        } catch (error: Exception) {
            failed(contact)
            log("direct hand-over failed: ${error.message.orEmpty().take(80)}")
            false
        }
    }

    /** Why [reachableAddress] gave nothing, in words for the log (no addresses or names). */
    private fun whyNotReachable(contact: String): String {
        val friend = friends()[contact]
        return when {
            !enabled() -> "direct is off"
            // Tells apart "known friend, no direct address" from "not in the friends list at all"
            // (a group id, or a friend list that has not loaded) without logging any id or address.
            friend == null -> "this is not a friend with a shared address (${friends().size} friends listed)"
            friend.onion == null -> "this friend has not shared a direct address yet (wake-up address ${if (friend.push != null) "held" else "not held"})"
            friend.onionWeek != isoWeek(wall()) -> "this friend's address is from an older week"
            else -> "this friend failed a moment ago; trying again within 2 minutes"
        }
    }

    private fun failed(contact: String) { directFailedUntil[contact] = elapsed() + BACKOFF_MS }

    /** The friend's onion address when direct is on, it was made this week and they have not just failed. */
    private fun reachableAddress(contact: String): String? {
        if (!enabled() || contact.isEmpty()) return null
        val friend = friends()[contact] ?: return null
        val address = friend.onion ?: return null
        if (friend.onionWeek != isoWeek(wall())) return null
        if ((directFailedUntil[contact] ?: 0L) > elapsed()) return null
        return address
    }

    /**
     * Yap came to the foreground: for each friend with a fresh onion address, opens one connection
     * in the background so the Tor circuit and their descriptor are ready before the user sends.
     * The connection is closed after [WARM_HOLD_MS]; a friend is warmed at most once in that time.
     */
    fun warmUp() {
        val now = elapsed()
        for (contact in friends().keys.toList()) {
            val address = reachableAddress(contact) ?: continue
            val last = lastWarm[contact]
            if (last != null && now - last < WARM_HOLD_MS) continue
            lastWarm[contact] = now
            try {
                warmThread.execute {
                    try {
                        val data = native("internet_direct_warm", JSONObject().put("path", path).put("address", address).put("hold_ms", WARM_HOLD_MS))
                        if (data.optBoolean("warm")) {
                            presence.connected(contact, elapsed() + WARM_HOLD_MS)
                            changed()
                            log("warm-up connection open")
                        } else { failed(contact); log("warm-up did not connect (${data.optString("reason").take(40)})") }
                    } catch (error: Exception) { failed(contact); log("warm-up failed: ${error.message.orEmpty().take(80)}") }
                }
            } catch (_: java.util.concurrent.RejectedExecutionException) { lastWarm.remove(contact) }
        }
    }

    /** Wakes the friend's phone with an empty push through Tor: at most once every 30 seconds per friend. */
    fun wake(contact: String) {
        val url = friends()[contact]?.push ?: run { log("no wake-up sent: this friend has not shared a wake-up address"); return }
        val now = elapsed()
        if (lastPush.size >= 512) lastPush.values.removeAll { now - it > 30_000 }
        val last = lastPush[contact]
        if (last != null && now - last < 30_000) return
        lastPush[contact] = now
        try {
            pushThread.execute {
                try {
                    val began = elapsed()
                    val status = native("internet_push", JSONObject().put("path", path).put("url", url)).optInt("status")
                    log("wake-up sent, status $status, ${elapsed() - began} ms")
                } catch (error: Exception) { log("wake-up failed: ${error.message.orEmpty().take(80)}") }
            }
        } catch (_: java.util.concurrent.RejectedExecutionException) {}
    }

    fun close() { hosting = null; hostThread.shutdownNow(); pushThread.shutdownNow(); warmThread.shutdownNow() }
}

/** Longest wait for Tor to publish the onion service before trying again later. */
internal const val PUBLISH_LIMIT_MS = 180_000L
/** A friend who failed a direct attempt is skipped for this long. */
internal const val BACKOFF_MS = 120_000L
/** A warm-up connection stays open this long. */
internal const val WARM_HOLD_MS = 20_000L
