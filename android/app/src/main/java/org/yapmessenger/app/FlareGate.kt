package org.yapmessenger.app

/**
 * The flare gate of flare engine specification 1.10: a per-link and a phone-wide allowance of Flare frames and bytes in
 * 60-second windows. It is separate from the message gate and from [FloodGuard]: Flare frames never count against messages, and
 * messages never count against Flare. The model and its arithmetic are in `flare/src/gate.rs`.
 */
internal class FlareGate(
    private val elapsed: () -> Long,
    private val linkFrames: Long = LINK_FRAMES,
    private val linkBytes: Long = LINK_BYTES,
    private val phoneFrames: Long = PHONE_FRAMES,
    private val phoneBytes: Long = PHONE_BYTES
) {
    enum class Verdict {
        /** This link and the phone-wide allowance both have room. */
        Ok,
        /** This link has used its own allowance: the sender is flooding and the link is closed. */
        LinkOver,
        /** All links together have used the phone-wide allowance. The link stays open and nothing is blamed on it. */
        SharedOver
    }

    /** A fixed 60-second window that starts at its first charge. */
    private class Window(var start: Long, var frames: Long = 0, var bytes: Long = 0) {
        fun roll(now: Long) { if (now - start >= WINDOW_MS) { start = now; frames = 0; bytes = 0 } }
    }

    private val links = HashMap<Long, Window>()
    private var phone: Window? = null

    /** Charges one frame of [size] bytes (the length-prefix size) on [link]. */
    @Synchronized fun charge(link: Long, size: Int): Verdict {
        val now = elapsed()
        val own = links.getOrPut(link) { Window(now) }
        own.roll(now)
        own.frames += 1
        own.bytes += size
        if (own.frames > linkFrames || own.bytes > linkBytes) return Verdict.LinkOver
        val all = phone ?: Window(now).also { phone = it }
        all.roll(now)
        if (all.frames + 1 > phoneFrames || all.bytes + size > phoneBytes) return Verdict.SharedOver
        all.frames += 1
        all.bytes += size
        return Verdict.Ok
    }

    /** Forgets a closed link's own window. The phone-wide window is not given back. */
    @Synchronized fun forget(link: Long) { links.remove(link) }

    companion object {
        const val WINDOW_MS = 60_000L
        const val LINK_FRAMES = 800L
        const val PHONE_FRAMES = 3_300L
        const val LINK_BYTES = 11_534_336L
        const val PHONE_BYTES = 33_554_432L
    }
}

/** What [MeshHub] tells the Flare host. Calls come from reader and writer threads and must not block. */
internal interface FlareLinks {
    /** Nearby mode is active: Flare frames are wanted. When false they are thrown away without being kept. */
    val nearbyActive: Boolean
    fun linkUp(peer: MeshHub.Peer)
    fun linkDown(peer: MeshHub.Peer)
    /** One accepted frame; false when the bounded queue in front of the flare thread had no room for it. */
    fun frame(peer: MeshHub.Peer, type: Int, payload: ByteArray): Boolean
    /** A frame from this link was dropped because of the phone-wide allowance or a full queue. */
    fun overload(peer: MeshHub.Peer)
    fun written(peer: MeshHub.Peer, frame: Long, millis: Long, ok: Boolean)
    fun dropped(peer: MeshHub.Peer, frame: Long)
}
