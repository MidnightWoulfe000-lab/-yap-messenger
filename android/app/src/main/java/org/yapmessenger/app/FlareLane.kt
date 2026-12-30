package org.yapmessenger.app

import org.json.JSONObject

/** The four switches of flare engine specification 1.9. */
internal data class FlareSwitches(val flareOn: Boolean, val enhanced: Boolean, val nearbyOn: Boolean, val internetOn: Boolean) {
    val nearbyActive get() = flareOn && !enhanced && nearbyOn
}

/** The latched flags of the control lane; the values are those of `flare/src/host.rs`, the rules of `flare/src/policy.rs`. */
internal object FlareFlags {
    const val CLEAR_NEARBY = 1
    const val CANCEL_FRIENDS_SENDS = 2
    const val HIDE_FRIENDS = 4
    const val DELETE_FRIENDS = 8
    const val CLEAR_HIDDEN_LIST = 16
    const val NEW_SESSION = 32
    const val HIDE_ME_NOW = CLEAR_NEARBY or CANCEL_FRIENDS_SENDS or DELETE_FRIENDS or CLEAR_HIDDEN_LIST or NEW_SESSION

    fun forTransition(previous: FlareSwitches, next: FlareSwitches): Int {
        var flags = 0
        if (previous.flareOn && !next.flareOn) flags = flags or CLEAR_NEARBY or CANCEL_FRIENDS_SENDS or HIDE_FRIENDS or NEW_SESSION
        if (!previous.enhanced && next.enhanced) flags = flags or HIDE_ME_NOW
        if (previous.nearbyOn && !next.nearbyOn) flags = flags or CLEAR_NEARBY or NEW_SESSION
        return flags
    }
}

/** One input for the engine: a small JSON object, and the bytes that go with it if there are any. */
internal class FlareInput(val json: JSONObject, val blob: ByteArray? = null)

/**
 * The control lane of specification 5.2, between the mesh threads and the flare thread. It holds state, not a history of
 * events: one record per link the engine has not finished with, one settings record whose flags are only ever added to, and
 * behind them a queue of at most 64 frames and 4 MiB. The same rules are modelled and tested in `flare/src/lane.rs`.
 */
internal class FlareLane {
    private class Record(val transport: String) {
        var upPending = true
        var down = false
        var overload = false
        val reports = LinkedHashMap<Long, JSONObject>()
    }
    private class Frame(val sequence: Long, val link: Long, val type: Int, val bytes: ByteArray)

    private val records = LinkedHashMap<Long, Record>()
    private val frames = ArrayDeque<Frame>()
    private var frameBytes = 0
    private var sequence = 0L
    private var switches: FlareSwitches? = null
    private var dirty = false
    private var flags = 0
    private var settingsSequence = 0L
    private var tick = false
    private var hiddenLoad: JSONObject? = null

    @Synchronized fun recordCount() = records.size
    @Synchronized fun queuedFrames() = frames.size
    @Synchronized fun current() = switches

    /** The stored values, once at start, with the stored hidden-poster list ahead of them. */
    @Synchronized fun start(initial: FlareSwitches, hidden: JSONObject?) {
        hiddenLoad = hidden
        switches = initial
        dirty = true
        settingsSequence = ++sequence
    }

    /** Merges a change into the settings record. Nothing before [start]; the start reads the stored values itself. */
    @Synchronized fun change(edit: (FlareSwitches) -> FlareSwitches): Boolean {
        val previous = switches ?: return false
        val next = edit(previous)
        if (next == previous) return false
        flags = flags or FlareFlags.forTransition(previous, next)
        switches = next
        dirty = true
        settingsSequence = ++sequence
        return true
    }

    /** "Hide me now": everything cleared in both modes and Flare stored off (the host stores it). */
    @Synchronized fun hideMeNow(): Boolean {
        val previous = switches ?: return false
        flags = flags or FlareFlags.HIDE_ME_NOW
        switches = previous.copy(flareOn = false)
        dirty = true
        settingsSequence = ++sequence
        return true
    }

    @Synchronized fun tick() { tick = true }
    @Synchronized fun linkUp(link: Long, transport: String) { records.getOrPut(link) { Record(transport) } }

    /** A link that came and went before the engine heard of it is forgotten outright, with its frames. */
    @Synchronized fun linkDown(link: Long) {
        val record = records[link] ?: return
        if (record.upPending) records.remove(link) else { record.down = true; record.reports.clear() }
        frames.removeAll { frame -> (frame.link == link).also { if (it) frameBytes -= frame.bytes.size } }
    }

    @Synchronized fun overload(link: Long) { records[link]?.overload = true }

    @Synchronized fun written(link: Long, frame: Long, millis: Long, ok: Boolean) =
        report(link, frame, JSONObject().put("type", "written").put("link", link).put("frame", frame).put("millis", millis).put("ok", ok))
    @Synchronized fun dropped(link: Long, frame: Long) =
        report(link, frame, JSONObject().put("type", "dropped").put("link", link).put("frame", frame))

    private fun report(link: Long, frame: Long, json: JSONObject) {
        val record = records[link] ?: return
        if (!record.down && (record.reports.size < MAX_REPORTS || frame in record.reports)) record.reports[frame] = json
    }

    /** False when the queue has no room: the frame is dropped and the link's overload flag set. */
    @Synchronized fun frame(link: Long, type: Int, bytes: ByteArray): Boolean {
        if (records[link]?.down != false) return false
        if (frames.size >= MAX_FRAMES || frameBytes + bytes.size > MAX_BYTES) { overload(link); return false }
        frames.addLast(Frame(++sequence, link, type, bytes)); frameBytes += bytes.size
        return true
    }

    @Synchronized fun hasWork() = hiddenLoad != null || dirty || tick || frames.isNotEmpty() ||
        records.values.any { it.upPending || it.down || it.overload || it.reports.isNotEmpty() }

    /** Everything that is not a frame, in the order the engine takes it. */
    @Synchronized fun takeControl(): List<FlareInput> {
        val out = ArrayList<FlareInput>()
        hiddenLoad?.let { out += FlareInput(JSONObject().put("type", "hidden_load").put("list", it)) }
        hiddenLoad = null
        val now = switches
        if (dirty && now != null) {
            // Everything queued before a clearing is being cleared anyway.
            if (flags and FlareFlags.CLEAR_NEARBY != 0)
                frames.removeAll { frame -> (frame.sequence < settingsSequence).also { if (it) frameBytes -= frame.bytes.size } }
            out += FlareInput(JSONObject().put("type", "settings").put("flare_on", now.flareOn).put("enhanced", now.enhanced)
                .put("nearby_on", now.nearbyOn).put("internet_on", now.internetOn).put("flags", flags))
            flags = 0; dirty = false
        }
        for ((link, record) in records) if (record.upPending) {
            out += FlareInput(JSONObject().put("type", "link_up").put("link", link).put("transport", record.transport))
            record.upPending = false
        }
        for ((link, record) in records) {
            record.reports.values.forEach { out += FlareInput(it) }
            record.reports.clear()
            if (record.overload) { record.overload = false; out += FlareInput(JSONObject().put("type", "overload").put("link", link)) }
        }
        val gone = records.filterValues { it.down }.keys.toList()
        gone.forEach { out += FlareInput(JSONObject().put("type", "link_down").put("link", it)); records.remove(it) }
        if (tick) { tick = false; out += FlareInput(JSONObject().put("type", "tick")) }
        return out
    }

    /** One frame at a time, so that control inputs arriving meanwhile go first. */
    @Synchronized fun takeFrame(): FlareInput? {
        val frame = frames.removeFirstOrNull() ?: return null
        frameBytes -= frame.bytes.size
        return FlareInput(JSONObject().put("type", "frame").put("link", frame.link).put("frame_type", frame.type), frame.bytes)
    }

    companion object {
        const val MAX_REPORTS = 4
        const val MAX_FRAMES = 64
        const val MAX_BYTES = 4 * 1024 * 1024
    }
}
