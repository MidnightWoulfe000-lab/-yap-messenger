package org.yapmessenger.app

import java.io.Closeable
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.InputStream
import java.io.OutputStream
import java.security.SecureRandom
import java.util.Base64
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.Semaphore
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong

/**
 * Local mesh link layer (v2), shared by every nearby transport (Bluetooth, Wi-Fi).
 *
 * Privacy rule: nothing sent before or during link setup may be permanent.
 * A link is identified only by a random [LinkIdentity] that changes on every start
 * and every 10–20 minutes. The messaging route token (the long-lived mailbox ID)
 * and identity keys are never used to discover or name a link.
 * See docs/proposals/local-mesh-v2.md.
 *
 * This class has no Android dependencies so it can be unit-tested on the JVM.
 */
internal object MeshFrames {
    const val HELLO = 1
    const val ENVELOPE = 4; const val ACK = 5; const val KEEPALIVE = 6
    /** `PAIR_FIND`: format version (1) then the 32-byte bundle commitment of the QR the sender scanned. */
    const val PAIR_FIND = 7
    /** Retired in v3.1 (frame type 8 is never reused): a phone ignores one that arrives. */
    const val DELIVERED_RETIRED = 8
    /** `GROUP_ENVELOPE`: laid out like `ENVELOPE`, for routing class 2. */
    const val GROUP_ENVELOPE = 9
    /** `OFFER`: offer ID (8), entry count (1, 1 to 64), then per entry relay key (48), class (1), given (1). */
    const val OFFER = 11
    /** `WANT`: offer ID (8), status (1), 64-bit map (8): exactly 17 bytes. */
    const val WANT = 12
    /** `PAIR_HANDSHAKE`: one Noise handshake message, exactly 48 bytes. */
    const val PAIR_HANDSHAKE = 17
    /** `PAIR_DATA`: one Noise transport message (17 to 65,535 bytes). */
    const val PAIR_DATA = 18
    /** Flare, nearby mode (flare engine specification 1.2). A proposal with no cryptographic review: debug builds only. */
    const val FLARE_OFFER = 32
    const val FLARE_WANT = 33
    const val FLARE_HEAD = 34
    const val FLARE_CHUNK = 35
    const val FLARE_STOP = 36
    /** A full envelope (65,536) plus offer ID (8), index (1), given (1), stamp (8) and the type byte. */
    const val MAX_FRAME = 65_555
    const val ID_BYTES = 16
    const val NONCE_BYTES = 8
    const val HELLO_BYTES = ID_BYTES + NONCE_BYTES

    fun isFlare(type: Int) = type in FLARE_OFFER..FLARE_STOP
    /** The payload lengths (after the type byte) each Flare type may have; anything else is a framing error. */
    fun flareLengthAllowed(type: Int, payload: Int): Boolean = when (type) {
        FLARE_OFFER -> payload in 29..649 && (payload - 9) % 20 == 0
        FLARE_WANT -> payload == 13
        FLARE_HEAD -> payload == 159
        FLARE_CHUNK -> payload in 11..16_394
        FLARE_STOP -> payload == 10
        else -> false
    }
}

internal enum class MeshTransport { BLUETOOTH, WIFI }

/**
 * What actually carries a link, for display only. [MeshTransport] stays two-valued because
 * duplicate handling only cares whether a link is Wi-Fi; this tells the user which Wi-Fi.
 */
internal enum class MeshLink(val label: String, val rank: Int) {
    // rank: which to keep when two links reach the same phone (higher wins). Aware is direct
    // and long-range; a router link dies when either phone leaves the network.
    BLUETOOTH("Bluetooth", 0), WIFI_NETWORK("Wi-Fi network", 1), WIFI_DIRECT("Wi-Fi Direct", 2), WIFI_AWARE("Wi-Fi Aware", 3);
    companion object {
        /** Android gives Wi-Fi Direct groups 192.168.49.0/24; any other Wi-Fi address is a shared network or hotspot. */
        fun forWifiAddress(address: String?): MeshLink = if (address?.startsWith("192.168.49.") == true) WIFI_DIRECT else WIFI_NETWORK
    }
}

internal fun meshToken(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

/** Unsigned lexicographic comparison of equal-length byte arrays. */
internal fun compareBytes(a: ByteArray, b: ByteArray): Int {
    for (i in 0 until minOf(a.size, b.size)) {
        val d = (a[i].toInt() and 255) - (b[i].toInt() and 255)
        if (d != 0) return d
    }
    return a.size - b.size
}

/**
 * Random, short-lived link ID. Rotates on [start] and after a jittered period.
 * The previous ID is remembered briefly so our own lingering adverts are not
 * mistaken for another phone.
 */
internal class LinkIdentity(
    private val elapsed: () -> Long,
    private val random: SecureRandom = SecureRandom(),
    private val minimumMs: Long = 10 * 60_000L,
    private val jitterMs: Long = 10 * 60_000L
) {
    @Volatile private var id = fresh()
    @Volatile private var previous: ByteArray? = null
    @Volatile private var rotateAt = 0L
    private fun fresh() = ByteArray(MeshFrames.ID_BYTES).also(random::nextBytes)
    private fun schedule() { rotateAt = elapsed() + minimumMs + (random.nextDouble() * jitterMs).toLong() }
    init { schedule() }
    fun current(): ByteArray = id.clone()
    @Synchronized fun rotate() { previous = id; id = fresh(); schedule() }
    /** Returns true when the ID changed. */
    @Synchronized fun rotateIfDue(): Boolean { if (elapsed() < rotateAt) return false; rotate(); return true }
    fun isOwn(candidate: ByteArray): Boolean = candidate.contentEquals(id) || previous?.contentEquals(candidate) == true
}

/** A connected byte stream from any transport. Closing it must unblock reads. */
internal class MeshStream(val input: InputStream, val output: OutputStream, private val closer: Closeable, val remoteAddress: String? = null) : Closeable {
    override fun close() = closer.close()
}

internal class MeshHub(
    private val report: (String) -> Unit,
    private val changed: (Int) -> Unit,
    private val record: (Peer, Int, ByteArray) -> Unit,
    private val elapsed: () -> Long = { System.nanoTime() / 1_000_000 },
    val identity: LinkIdentity = LinkIdentity(elapsed),
    private val maximumLinks: Int = 12,
    private val helloTimeoutMs: Long = 12_000,
    private val idleTimeoutMs: Long = 25_000,
    private val keepaliveMs: Long = 12_000,
    private val frameLimit: () -> AdmissionGate = { AdmissionGate(240, 1024 * 1024, elapsed) },
    /** Diagnostic events (link up, link closed and why). Never pass IDs or content here. */
    private val trace: (String) -> Unit = {},
    /** Flare's host; null (a release build, or a test of messaging alone) throws Flare frames away. */
    private val flare: FlareLinks? = null,
    private val flareGate: FlareGate = FlareGate(elapsed)
) {
    private val random = SecureRandom()
    private val readers = Executors.newCachedThreadPool { task -> Thread(task, "yap-mesh-reader").apply { isDaemon = true } }
    private val writes = ThreadPoolExecutor(2, 2, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(128)) { task -> Thread(task, "yap-mesh-writer").apply { isDaemon = true } }
    private val timers: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { task -> Thread(task, "yap-mesh-timer").apply { isDaemon = true } }
    /** One Flare writer per peer at most (so at most the link limit), never on the two message workers. */
    private val flareWrites = Executors.newCachedThreadPool { task -> Thread(task, "yap-mesh-flare-writer").apply { isDaemon = true } }
    private val peers = HashMap<String, Peer>()
    private val nextLinkNumber = AtomicLong(1)
    /** Messages waiting for a write token, across all peers. */
    private val queuedLock = Any()
    private var queuedFrames = 0
    private var queuedBytes = 0
    private var slots = 0
    @Volatile private var running = false
    @Volatile private var closedForever = false
    private val rotationListeners = mutableListOf<() -> Unit>()

    init { timers.scheduleWithFixedDelay({ runCatching { watch() } }, 5, 5, TimeUnit.SECONDS) }

    /** Transports call this so they can refresh adverts (for example the Wi-Fi service name). */
    fun onRotate(listener: () -> Unit) { synchronized(rotationListeners) { rotationListeners += listener } }

    /**
     * A fresh link ID only when actually starting. Calling this while running used to
     * rotate the ID under live links and adverts, so phones linked to their own stale
     * adverts and both sides of a pair thought they were the initiator.
     */
    @Synchronized fun start() { if (closedForever || running) return; identity.rotate(); running = true }
    fun stop() { running = false; peersSnapshot().forEach { it.close("nearby messaging stopped") }; changed(0) }
    fun close() { closedForever = true; stop(); timers.shutdownNow(); readers.shutdownNow(); writes.shutdownNow(); flareWrites.shutdownNow() }
    val isRunning get() = running

    fun connections(): List<Peer> = peersSnapshot()
    fun isLinked(id: ByteArray): Boolean = synchronized(peers) { peers.containsKey(meshToken(id)) }
    /** What carries the current link to [id], or null if there is none. */
    fun linkTo(id: ByteArray): MeshLink? = synchronized(peers) { peers[meshToken(id)]?.link }
    private fun peersSnapshot() = synchronized(peers) { peers.values.toList() }

    /**
     * Adopt a connected stream. [expected] is the remote link ID learnt during discovery
     * (Bluetooth reads it from GATT); the remote HELLO must then match it.
     */
    fun attach(stream: MeshStream, transport: MeshTransport, outbound: Boolean, expected: ByteArray? = null,
               link: MeshLink = if (transport == MeshTransport.BLUETOOTH) MeshLink.BLUETOOTH else MeshLink.forWifiAddress(stream.remoteAddress)): Peer? {
        val accepted = synchronized(peers) {
            if (!running || slots >= maximumLinks) false else { slots++; true }
        }
        if (!accepted) { runCatching { stream.close() }; return null }
        return try {
            val peer = Peer(stream, transport, outbound, expected, link)
            readers.execute { peer.readLoop() }; peer
        } catch (_: Exception) {
            synchronized(peers) { slots-- }; runCatching { stream.close() }; null
        }
    }

    private fun watch() {
        if (!running) return
        if (identity.rotateIfDue()) {
            // Links made with the old ID would otherwise keep it alive. Drop them;
            // transports reconnect under the new ID and queued ciphertext is retried.
            peersSnapshot().forEach { it.close("link ID rotation (by design)") }
            synchronized(rotationListeners) { rotationListeners.toList() }.forEach { runCatching { it() } }
            return
        }
        val now = elapsed()
        peersSnapshot().forEach { peer ->
            // Read once: a write that finishes between two reads would leave 0 here and look stalled for ever.
            val writeStarted = peer.writeStarted
            if (now - peer.lastRead > idleTimeoutMs) peer.close("nothing received for ${idleTimeoutMs / 1000} s")
            else if (writeStarted > 0 && now - writeStarted > (if (peer.writingFlare) FLARE_STALL_MS else MESSAGE_STALL_MS))
                peer.close(if (peer.writingFlare) "a Flare write stalled for 8 s" else "a write stalled for 20 s")
            else if (now - peer.lastWrite > keepaliveMs) peer.send(MeshFrames.KEEPALIVE, ByteArray(0))
        }
    }

    private fun reserve(bytes: Int): Boolean = synchronized(queuedLock) {
        if (queuedFrames >= HUB_QUEUE_FRAMES || queuedBytes + bytes > HUB_QUEUE_BYTES) false
        else { queuedFrames++; queuedBytes += bytes; true }
    }
    private fun unreserve(frames: Int, bytes: Int) = synchronized(queuedLock) { queuedFrames -= frames; queuedBytes -= bytes }
    /** Messages waiting across all peers, as (frames, bytes). */
    fun queuedMessages(): Pair<Int, Int> = synchronized(queuedLock) { queuedFrames to queuedBytes }

    private class Outgoing(val type: Int, val bytes: ByteArray, val key: String?) { val size get() = bytes.size + 1 }
    private class FlareOut(val frame: Long, val offer: String?, val entry: Int, val bytes: ByteArray)

    /**
     * Two phones can end up with two links to each other (both dialled, or Bluetooth
     * and Wi-Fi at once). Both sides must keep the SAME one, so the choice uses only
     * values both sides know: the better [MeshLink.rank] (both ends label a link the same
     * way), then the link whose initiator sent the lower (ID, nonce) pair. Ranking by kind,
     * not just Wi-Fi versus Bluetooth, stops a dying router link beating a fresh Aware link.
     */
    private fun prefer(candidate: Peer, existing: Peer): Boolean {
        if (candidate.link.rank != existing.link.rank) return candidate.link.rank > existing.link.rank
        return compareBytes(candidate.initiatorKey, existing.initiatorKey) < 0
    }

    inner class Peer internal constructor(
        private val stream: MeshStream,
        val transport: MeshTransport,
        val outbound: Boolean,
        private val expected: ByteArray?,
        /** What carries this link, for display. */
        val link: MeshLink = MeshLink.BLUETOOTH
    ) {
        /** Remote link ID (base64url). Empty until HELLO is accepted. */
        @Volatile var token = ""; private set
        @Volatile var lastRead = elapsed(); private set
        @Volatile var lastWrite = lastRead; private set
        @Volatile var writeStarted = 0L; private set
        @Volatile var writingFlare = false; private set
        /** The host's name for this link in Flare calls: never reused. */
        val number = nextLinkNumber.getAndIncrement()
        internal var initiatorKey = ByteArray(0); private set
        @Volatile private var upAt = 0L
        private val closed = AtomicBoolean(false)
        private val input = DataInputStream(stream.input)
        private val output = DataOutputStream(stream.output)
        private val inflight = LinkedHashMap<String, Long>()
        private val frameBudget = frameLimit()
        private val localId = identity.current()
        private val localNonce = ByteArray(MeshFrames.NONCE_BYTES).also(random::nextBytes)
        val isClosed get() = closed.get()
        val remoteAddress get() = stream.remoteAddress

        /** Whoever holds it is this peer's only writer. Messages try it and never wait for it. */
        private val writeToken = Semaphore(1)
        private val queueLock = Any()
        private val messages = ArrayDeque<Outgoing>()
        private var messageBytes = 0
        private val flareFrames = ArrayDeque<FlareOut>()
        private var flareScheduled = false
        @Volatile private var flarePaceUntil = 0L
        private val flareLinkLock = Any()
        private var flareLinkUp = false
        private var overflow: ByteArray? = null

        /** Messages waiting on this peer, as (frames, bytes). */
        fun queuedMessages(): Pair<Int, Int> = synchronized(queueLock) { messages.size to messageBytes }

        /** Only with [writeToken] held. */
        private fun write(type: Int, bytes: ByteArray, flareFrame: Boolean = false) {
            check(!closed.get() && bytes.size + 1 <= MeshFrames.MAX_FRAME)
            writingFlare = flareFrame
            writeStarted = elapsed()
            // One write per frame. Bluetooth L2CAP sends every write() as its own packet, so
            // writing length, type and body separately made a keepalive (empty body) end in a
            // zero-length packet. Some phones (a Nothing Phone) then misread the stream and
            // dropped every Bluetooth link at the first keepalive, 12-13 s after connecting.
            val frame = java.nio.ByteBuffer.allocate(5 + bytes.size).putInt(bytes.size + 1).put(type.toByte()).put(bytes).array()
            output.write(frame); output.flush()
            lastWrite = elapsed(); writeStarted = 0
        }

        fun send(type: Int, bytes: ByteArray, key: String? = null) {
            val item = Outgoing(type, bytes, key)
            synchronized(queueLock) {
                if (closed.get()) return
                if (key != null && synchronized(inflight) { inflight[key]?.let { elapsed() - it < 10_000 } == true }) return
                // What does not fit is dropped unmarked: the outbox keeps the ciphertext and retries.
                if (messages.size >= PEER_QUEUE_FRAMES || messageBytes + item.size > PEER_QUEUE_BYTES || !reserve(item.size)) return
                if (key != null) synchronized(inflight) {
                    while (inflight.size >= 1024) inflight.remove(inflight.keys.first())
                    inflight[key] = elapsed()
                }
                messages.addLast(item); messageBytes += item.size
            }
            try { writes.execute { if (writeToken.tryAcquire()) finishHolding() } }
            catch (_: RejectedExecutionException) { /* Outbox keeps ciphertext for retry. */
                synchronized(queueLock) {
                    if (messages.remove(item)) {
                        messageBytes -= item.size; unreserve(1, item.size)
                        if (key != null) synchronized(inflight) { inflight.remove(key) }
                    }
                }
            }
        }

        /** Writes every queued message. Only with [writeToken] held. */
        private fun writeQueued() {
            while (!closed.get()) {
                val item = synchronized(queueLock) {
                    messages.removeFirstOrNull()?.also { messageBytes -= it.size; unreserve(1, it.size) }
                } ?: return
                try { write(item.type, item.bytes) } catch (e: Exception) { close("write failed: ${e.javaClass.simpleName}") }
            }
        }

        /**
         * The one way a holder gives up [writeToken]: write what is queued, release, then look again. A sender queues first and
         * tries the token second, so a message whose try failed is seen by the holder's look after its release.
         */
        private fun finishHolding() {
            while (true) {
                try { writeQueued() } finally { writeToken.release() }
                if (closed.get() || synchronized(queueLock) { messages.isEmpty() } || !writeToken.tryAcquire()) return
            }
        }

        /** Queues a Flare frame ([frame] is type byte then payload). The engine's four credits keep the queue within bounds. */
        fun sendFlare(id: Long, offer: String?, entry: Int, frame: ByteArray) {
            val queued = synchronized(queueLock) {
                if (closed.get() || flareFrames.size >= PEER_FLARE_FRAMES || frame.isEmpty()) false
                else { flareFrames.addLast(FlareOut(id, offer, entry, frame)); true }
            }
            if (!queued) { flare?.dropped(this, id); return }
            val start = synchronized(queueLock) { if (flareScheduled) false else { flareScheduled = true; true } }
            if (start) runFlareWriter()
        }

        /** Removes queued Flare frames of one entry, or all of them when [offer] is null. A frame being written finishes. */
        fun cancelFlare(offer: String? = null, entry: Int = 0) {
            val removed = synchronized(queueLock) {
                val gone = flareFrames.filter { offer == null || (it.offer == offer && it.entry == entry) }
                flareFrames.removeAll(gone.toSet())
                gone
            }
            removed.forEach { flare?.dropped(this, it.frame) }
        }

        private fun runFlareWriter() { try { flareWrites.execute(::writeFlare) } catch (_: RejectedExecutionException) { } }
        private fun laterFlare(ms: Long) { try { timers.schedule(::runFlareWriter, ms, TimeUnit.MILLISECONDS) } catch (_: RejectedExecutionException) { } }

        /** One task per peer at most: a frame at a time, messages first, never waiting for the token or the pacing gap. */
        private fun writeFlare() {
            while (true) {
                synchronized(queueLock) { if (closed.get() || flareFrames.isEmpty()) { flareScheduled = false; return } }
                val wait = flarePaceUntil - elapsed()
                if (wait > 0) { laterFlare(wait); return }
                if (!writeToken.tryAcquire()) { laterFlare(10); return }
                try {
                    writeQueued()
                    val next = if (closed.get()) null else synchronized(queueLock) { flareFrames.removeFirstOrNull() }
                    if (next != null) {
                        val started = elapsed()
                        var ok = false
                        try { write(next.bytes[0].toInt() and 255, next.bytes.copyOfRange(1, next.bytes.size), flareFrame = true); ok = true }
                        catch (e: Exception) { close("write failed: ${e.javaClass.simpleName}") }
                        val took = elapsed() - started
                        // At most 70% of the link's send time goes to Flare.
                        flarePaceUntil = elapsed() + took * 43 / 100
                        flare?.written(this, next.frame, took, ok)
                    }
                } finally { finishHolding() }
            }
        }

        fun consumeAck(key: String): Boolean = synchronized(inflight) { inflight.remove(key) != null }

        internal fun readLoop() {
            val deadline = timers.schedule({ if (token.isEmpty()) close("no HELLO within ${helloTimeoutMs / 1000} s") }, helloTimeoutMs, TimeUnit.MILLISECONDS)
            try {
                writeToken.acquireUninterruptibly()
                try { write(MeshFrames.HELLO, localId + localNonce) } finally { finishHolding() }
                var first = true
                while (!closed.get() && running) {
                    val size = input.readInt(); check(size in 1..MeshFrames.MAX_FRAME)
                    // The type is read before anything is charged: Flare has its own gate and never draws on the message gate.
                    val type = input.readUnsignedByte()
                    if (!first && MeshFrames.isFlare(type)) { flareFrame(type, size); continue }
                    check(frameBudget.allow(size))
                    val bytes = ByteArray(size - 1); input.readFully(bytes)
                    lastRead = elapsed()
                    if (first) {
                        check(type == MeshFrames.HELLO && bytes.size == MeshFrames.HELLO_BYTES)
                        val remoteId = bytes.copyOfRange(0, MeshFrames.ID_BYTES)
                        val remoteNonce = bytes.copyOfRange(MeshFrames.ID_BYTES, MeshFrames.HELLO_BYTES)
                        check(!identity.isOwn(remoteId)) // our own advert, or a reflected HELLO
                        check(expected == null || expected.contentEquals(remoteId))
                        initiatorKey = if (outbound) localId + localNonce else remoteId + remoteNonce
                        val name = meshToken(remoteId)
                        val keep = synchronized(peers) {
                            val existing = peers[name]
                            when {
                                existing == null -> { peers[name] = this; null }
                                prefer(this, existing) -> { peers[name] = this; existing }
                                else -> this
                            }
                        }
                        if (keep === this) { trace("duplicate $transport link dropped; the existing link stays"); close(); return }
                        token = name
                        keep?.close("replaced by a newer duplicate $transport link")
                        upAt = elapsed()
                        trace("link up: ${link.label} ${if (outbound) "outbound" else "inbound"}")
                        first = false; changed(connections().size)
                        synchronized(flareLinkLock) { if (!closed.get()) { flare?.let { flareLinkUp = true; it.linkUp(this) } } }
                    } else if (type == MeshFrames.KEEPALIVE) check(bytes.isEmpty())
                    else {
                        check(type in MeshFrames.ENVELOPE..MeshFrames.ACK || type == MeshFrames.PAIR_FIND || type == MeshFrames.DELIVERED_RETIRED ||
                            type == MeshFrames.GROUP_ENVELOPE || type == MeshFrames.OFFER || type == MeshFrames.WANT ||
                            type == MeshFrames.PAIR_HANDSHAKE || type == MeshFrames.PAIR_DATA)
                        if (type == MeshFrames.DELIVERED_RETIRED) continue // ignored, never acted on
                        when (type) {
                            MeshFrames.ACK -> check(bytes.size == 9)
                            MeshFrames.WANT -> check(bytes.size == 17)
                            MeshFrames.OFFER -> check(bytes.size in 59..3_209 && (bytes.size - 9) % 50 == 0)
                            MeshFrames.ENVELOPE, MeshFrames.GROUP_ENVELOPE -> check(bytes.size >= 18 + 76)
                            MeshFrames.PAIR_FIND -> check(bytes.size == 33)
                            MeshFrames.PAIR_HANDSHAKE -> check(bytes.size == 48)
                            MeshFrames.PAIR_DATA -> check(bytes.size in 17..65_535)
                        }
                        record(this, type, bytes)
                    }
                }
            } catch (e: Exception) { close("connection ended: ${e.javaClass.simpleName}") } // type only: messages can hold addresses
            // Reconnect retries durable ciphertext; no inferred receipt.
            finally { deadline.cancel(false); close("closed"); synchronized(peers) { slots-- } }
        }

        /** Flare types 32 to 36, after HELLO (specification 1.10). */
        private fun flareFrame(type: Int, size: Int) {
            val length = size - 1
            check(MeshFrames.flareLengthAllowed(type, length)) // before anything is allocated
            when (flareGate.charge(number, size)) {
                FlareGate.Verdict.LinkOver -> { close("too much Flare traffic"); return }
                FlareGate.Verdict.SharedOver -> { discard(length); flare?.overload(this) }
                FlareGate.Verdict.Ok -> {
                    val host = flare
                    if (host != null && host.nearbyActive) {
                        val bytes = ByteArray(length); input.readFully(bytes)
                        if (!host.frame(this, type, bytes)) host.overload(this)
                    } else discard(length)
                }
            }
            lastRead = elapsed()
        }

        private fun discard(length: Int) {
            val buffer = overflow ?: ByteArray(4096).also { overflow = it }
            var left = length
            while (left > 0) { val n = minOf(left, buffer.size); input.readFully(buffer, 0, n); left -= n }
        }

        fun close(why: String = "closed by its transport") {
            if (!closed.compareAndSet(false, true)) return
            if (token.isNotEmpty()) trace("link closed: ${link.label}, $why, after ${(elapsed() - upAt) / 1000} s")
            val removed = synchronized(peers) { if (token.isNotEmpty() && peers[token] === this) { peers.remove(token); true } else false }
            runCatching { stream.close() }
            synchronized(queueLock) {
                unreserve(messages.size, messageBytes); messages.clear(); messageBytes = 0
                flareFrames.clear()
            }
            synchronized(flareLinkLock) { if (flareLinkUp) { flareLinkUp = false; flare?.linkDown(this) } }
            flareGate.forget(number)
            if (removed) changed(connections().size)
        }
    }

    private companion object {
        const val PEER_QUEUE_FRAMES = 32
        const val PEER_QUEUE_BYTES = 1024 * 1024
        const val HUB_QUEUE_FRAMES = 128
        const val HUB_QUEUE_BYTES = 8 * 1024 * 1024
        const val PEER_FLARE_FRAMES = 4
        const val FLARE_STALL_MS = 8_000L
        const val MESSAGE_STALL_MS = 20_000L
    }
}
