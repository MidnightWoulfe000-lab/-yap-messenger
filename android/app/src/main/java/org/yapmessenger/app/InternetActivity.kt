package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** How Tor is doing for the internet route. Idle means nothing has been tried (or the last try failed). */
internal enum class TorState { Idle, Starting, Ready }

/** The last post to the relays: how many stored it, how many were tried (0 if unknown), and when (wall clock milliseconds). */
internal data class PostRecord(val stored: Int, val tried: Int, val atMs: Long)

/** The last collection from the relays: the most relays that answered for any one label, and when. */
internal data class CollectRecord(val answered: Int, val atMs: Long)

/**
 * What the internet route has really done, in memory only, for the Network screen. Written by
 * [NostrTransport] from its own threads when something actually happens; nothing is estimated.
 */
internal object InternetActivity {
    var tor by mutableStateOf(TorState.Idle); private set
    var lastPost by mutableStateOf<PostRecord?>(null); private set
    var lastCollect by mutableStateOf<CollectRecord?>(null); private set

    /**
     * Relay host to the wall-clock time it last stored a post or answered a check. Only real answers go in.
     * An immutable map replaced under a lock: several network threads write, and pruning a shared mutable
     * state map from them could leave readers with an emptied or half-pruned list.
     */
    var relayTimes by mutableStateOf<Map<String, Long>>(emptyMap()); private set
    private val relayLock = Any()

    fun noteTor(state: TorState) { if (tor != state) tor = state }
    fun notePost(stored: Int, tried: Int, atMs: Long) { lastPost = PostRecord(stored, tried, atMs) }
    fun noteCollect(answered: Int, atMs: Long) { lastCollect = CollectRecord(answered, atMs) }

    /** Relays that stored a post or answered a check just now. Times only move forward; an empty list changes nothing. */
    fun noteRelayHosts(hosts: Collection<String>, atMs: Long) {
        if (hosts.isEmpty()) return
        synchronized(relayLock) { relayTimes = mergeRelayTimes(relayTimes, hosts, atMs) }
    }
}

/** [times] with [hosts] seen at [atMs]. A host's time never goes back; hosts unseen for over an hour are dropped. */
internal fun mergeRelayTimes(times: Map<String, Long>, hosts: Collection<String>, atMs: Long): Map<String, Long> {
    val next = HashMap(times)
    for (host in hosts) {
        val clean = host.trim().lowercase()
        if (clean.isNotEmpty() && (next[clean] ?: Long.MIN_VALUE) < atMs) next[clean] = atMs
    }
    next.entries.removeAll { atMs - it.value > RELAY_LIST_MS }
    return next
}

/** Distinct relays seen in the last hour. The sheet row, the radar node and the Relays page all use this. */
internal fun relaysSeenCount(times: Map<String, Long>, nowMs: Long): Int = times.values.count { nowMs - it in 0..RELAY_LIST_MS }

/** The Relays row text: "16 relays · last answer 4 s ago", or "Connecting…" while nothing has been heard. */
internal fun relaysLine(times: Map<String, Long>, nowMs: Long, tor: TorState): String {
    val count = relaysSeenCount(times, nowMs)
    if (count == 0) return if (tor == TorState.Idle) "None heard yet" else "Connecting…"
    val newest = times.values.filter { nowMs - it in 0..RELAY_LIST_MS }.max()
    return "${relayCountLabel(count)} · last answer ${agoLabel(nowMs - newest)}"
}

/** "just now", "12 s ago", "5 min ago", "2 h ago". */
internal fun agoLabel(ageMs: Long): String {
    val seconds = ageMs.coerceAtLeast(0) / 1000
    return when {
        seconds < 5 -> "just now"
        seconds < 60 -> "$seconds s ago"
        seconds < 3600 -> "${seconds / 60} min ago"
        else -> "${seconds / 3600} h ago"
    }
}

/** "Stored by 2 of 3 relays · 12 s ago". */
internal fun postLine(record: PostRecord, nowMs: Long): String {
    val of = if (record.tried > 0) record.tried else 3
    return "Stored by ${record.stored} of $of relays · ${agoLabel(nowMs - record.atMs)}"
}

/** "3 relays answered · 40 s ago". */
internal fun collectLine(record: CollectRecord, nowMs: Long): String {
    val noun = if (record.answered == 1) "relay" else "relays"
    return "${record.answered} $noun answered · ${agoLabel(nowMs - record.atMs)}"
}

/** The Direct through Tor row: off, connected to a named friend, the last hand-over, or ready. Null while starting or failed with nothing to say. */
internal fun directLine(phase: DirectPhase, reached: List<Pair<String, DirectReach>>): String? {
    if (phase == DirectPhase.Off) return "Off"
    reached.firstOrNull { it.second.connectedNow }?.let { return "Connected to ${it.first} now" }
    reached.filter { it.second.minutesAgo != null }.minByOrNull { it.second.minutesAgo!! }?.let {
        val m = it.second.minutesAgo!!
        return if (m < 1) "Last direct message just now" else "Last direct message $m min ago"
    }
    return when (phase) {
        DirectPhase.Ready -> "Ready"
        DirectPhase.Starting -> "Starting…"
        else -> null
    }
}

/** How strongly a directly reached friend is drawn: full while connected, then fading over the hour after the last contact. */
internal fun directStrength(connectedNow: Boolean, minutesAgo: Int?): Float = when {
    connectedNow -> 1f
    minutesAgo == null || minutesAgo >= 60 -> 0f
    else -> 0.25f + 0.65f * (1f - minutesAgo / 60f)
}

/** Relay nodes on the radar fade out over this long after the relay last stored or answered. */
internal const val RELAY_FADE_MS = 5 * 60_000L

/** How strongly a relay host is drawn: full just now, nothing once [RELAY_FADE_MS] has passed. */
internal fun relayStrength(lastMs: Long, nowMs: Long): Float {
    val age = (nowMs - lastMs).coerceAtLeast(0)
    return if (age >= RELAY_FADE_MS) 0f else 1f - age.toFloat() / RELAY_FADE_MS
}

/**
 * A short label for a relay host: a leading "relay." or "nostr." and the final TLD are dropped when
 * something readable is left ("relay.damus.io" is "damus", "nostr.mom" stays "nostr.mom"). IP addresses
 * and anything that would shrink to nothing are kept whole.
 */
internal fun relayShortName(host: String): String {
    val clean = host.trim().lowercase()
    if (clean.isEmpty() || clean.all { it.isDigit() || it == '.' || it == ':' } || clean.contains(':') || clean.endsWith(".onion")) return clean
    var parts = clean.split('.').filter { it.isNotEmpty() }
    if (parts.size > 2 && (parts[0] == "relay" || parts[0] == "nostr")) parts = parts.drop(1)
    // A two-part host such as "nos.lol" is already short; the TLD only goes when more than that is left.
    if (parts.size > 2 || (parts.size == 2 && clean.split('.').size > 2)) parts = parts.dropLast(1)
    val name = parts.joinToString(".")
    return if (name.length >= 3) name else clean
}

/** Relays seen within this long are listed in the Internet section. */
internal const val RELAY_LIST_MS = 60 * 60_000L

/** "1 relay", "3 relays". */
internal fun relayCountLabel(count: Int): String = if (count == 1) "1 relay" else "$count relays"

/** "damus · 8 s ago" lines, newest first, at most [max], only relays seen within [RELAY_LIST_MS]. */
internal fun recentRelayLines(times: Map<String, Long>, nowMs: Long, max: Int = 5): List<String> =
    times.entries
        .filter { nowMs - it.value in 0..RELAY_LIST_MS }
        .sortedByDescending { it.value }
        .take(max)
        .map { "${relayShortName(it.key)} · ${agoLabel(nowMs - it.value)}" }
