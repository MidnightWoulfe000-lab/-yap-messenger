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

    fun noteTor(state: TorState) { if (tor != state) tor = state }
    fun notePost(stored: Int, tried: Int, atMs: Long) { lastPost = PostRecord(stored, tried, atMs) }
    fun noteCollect(answered: Int, atMs: Long) { lastCollect = CollectRecord(answered, atMs) }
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
