package org.yapmessenger.app

import org.junit.After
import org.junit.Assert.*
import org.junit.Test
import java.io.DataInputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.security.SecureRandom
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Flare in the mesh link layer (flare engine specification 6.2, items 2 to 5, 9, 11 and 12), with an injected slow or
 * stuck output stream in place of a radio. Nothing here says anything about real radios.
 */
class FlareMeshHubTest {
    private class Links : FlareLinks {
        @Volatile override var nearbyActive = true
        @Volatile var room = true
        val ups = CopyOnWriteArrayList<Long>()
        val downs = CopyOnWriteArrayList<Long>()
        val frames = CopyOnWriteArrayList<Triple<Long, Int, ByteArray>>()
        val overloads = CopyOnWriteArrayList<Long>()
        val written = CopyOnWriteArrayList<Triple<Long, Long, Boolean>>()
        val dropped = CopyOnWriteArrayList<Long>()
        override fun linkUp(peer: MeshHub.Peer) { ups += peer.number }
        override fun linkDown(peer: MeshHub.Peer) { downs += peer.number }
        override fun frame(peer: MeshHub.Peer, type: Int, payload: ByteArray): Boolean { if (!room) return false; frames += Triple(peer.number, type, payload); return true }
        override fun overload(peer: MeshHub.Peer) { overloads += peer.number }
        override fun written(peer: MeshHub.Peer, frame: Long, millis: Long, ok: Boolean) { written += Triple(peer.number, frame, ok) }
        override fun dropped(peer: MeshHub.Peer, frame: Long) { dropped += frame }
    }

    /** The hub's side of the stream: it can stick on one frame type, or take its time over every write. */
    private class Gate(private val out: OutputStream) : OutputStream() {
        @Volatile var stickOn = emptySet<Int>()
        @Volatile var delayMs = 0L
        @Volatile private var latch = CountDownLatch(1)
        @Volatile var stuckSince = 0L
        override fun write(b: Int) = out.write(b)
        override fun write(b: ByteArray, off: Int, len: Int) {
            if (len > 4 && (b[off + 4].toInt() and 255) in stickOn) { stuckSince = System.currentTimeMillis(); latch.await(60, TimeUnit.SECONDS) }
            if (delayMs > 0) Thread.sleep(delayMs)
            out.write(b, off, len)
        }
        override fun flush() = out.flush()
        fun release() { stickOn = emptySet(); latch.countDown(); latch = CountDownLatch(1) }
    }

    private class Sent(val type: Int, val bytes: ByteArray, val at: Long)

    /** A phone at the other end of one link, played by the test. */
    private inner class Remote(val hub: MeshHub) {
        lateinit var gate: Gate
        val peer: MeshHub.Peer
        private val socket: Socket
        val received = CopyOnWriteArrayList<Sent>()
        @Volatile var closedByHub = 0L
        init {
            val server = ServerSocket(0, 1, InetAddress.getLoopbackAddress())
            socket = Socket(InetAddress.getLoopbackAddress(), server.localPort)
            val accepted = server.accept(); server.close()
            sockets += socket; sockets += accepted
            gate = Gate(accepted.getOutputStream()); gates += gate
            val closer = java.io.Closeable { closedByHub = System.currentTimeMillis(); gate.release(); accepted.close() }
            peer = hub.attach(MeshStream(accepted.getInputStream(), gate, closer), MeshTransport.WIFI, outbound = false)!!
            send(MeshFrames.HELLO, ByteArray(MeshFrames.HELLO_BYTES).also(SecureRandom()::nextBytes))
            Thread {
                runCatching {
                    val input = DataInputStream(socket.getInputStream())
                    while (true) { val size = input.readInt(); val type = input.readUnsignedByte(); val body = ByteArray(size - 1); input.readFully(body); received += Sent(type, body, System.currentTimeMillis()) }
                }
            }.apply { isDaemon = true; start() }
            waitFor { peer.token.isNotEmpty() && received.any { it.type == MeshFrames.HELLO } }
        }
        @Synchronized fun send(type: Int, bytes: ByteArray) {
            socket.getOutputStream().write(ByteBuffer.allocate(5 + bytes.size).putInt(bytes.size + 1).put(type.toByte()).put(bytes).array())
            socket.getOutputStream().flush()
        }
        fun of(type: Int) = received.filter { it.type == type }
    }

    private val hubs = mutableListOf<MeshHub>()
    private val sockets = mutableListOf<Socket>()
    private val gates = mutableListOf<Gate>()
    private val messages = CopyOnWriteArrayList<Pair<Long, Int>>()

    private fun hub(links: Links?, gate: FlareGate? = null, messageFrames: Int = 240): MeshHub {
        val clock = { System.nanoTime() / 1_000_000 }
        return MeshHub(report = {}, changed = {}, record = { peer, type, _ -> messages += peer.number to type }, elapsed = clock,
            identity = LinkIdentity(clock), idleTimeoutMs = 120_000, frameLimit = { AdmissionGate(messageFrames, 8 * 1024 * 1024, clock) },
            flare = links, flareGate = gate ?: FlareGate(clock)).also { it.start(); hubs += it }
    }

    @After fun tearDown() { gates.forEach { it.release() }; hubs.forEach { it.close() }; sockets.forEach { runCatching { it.close() } } }

    private fun waitFor(timeoutMs: Long = 5_000, condition: () -> Boolean) {
        val until = System.currentTimeMillis() + timeoutMs
        while (!condition()) { check(System.currentTimeMillis() < until) { "condition not met" }; Thread.sleep(5) }
    }

    private fun offer() = ByteArray(29)
    private fun chunk(data: Int = 16_384) = ByteArray(10 + data)
    private fun envelope() = ByteArray(200)
    /** A typed frame as the engine hands it over: type byte, then payload. */
    private fun typed(payload: ByteArray, type: Int = MeshFrames.FLARE_CHUNK) = byteArrayOf(type.toByte()) + payload
    private val valid = mapOf(MeshFrames.FLARE_OFFER to 29, MeshFrames.FLARE_WANT to 13, MeshFrames.FLARE_HEAD to 159, MeshFrames.FLARE_CHUNK to 11, MeshFrames.FLARE_STOP to 10)

    // ---- 2 and 3: inactive and active.

    @Test fun anInactivePhoneDropsFlareFramesAndKeepsTheLink() {
        for (links in listOf(Links().apply { nearbyActive = false }, null)) {
            val remote = Remote(hub(links))
            valid.forEach { (type, size) -> remote.send(type, ByteArray(size)) }
            remote.send(MeshFrames.FLARE_CHUNK, chunk())
            remote.send(MeshFrames.ENVELOPE, envelope())
            waitFor { messages.any { it.first == remote.peer.number && it.second == MeshFrames.ENVELOPE } }
            assertFalse(remote.peer.isClosed)
            assertTrue(links == null || (links.frames.isEmpty() && links.overloads.isEmpty()))
            assertTrue("nothing is answered", remote.received.all { it.type == MeshFrames.HELLO || it.type == MeshFrames.KEEPALIVE })
        }
    }

    @Test fun aFloodAtAnInactivePhoneStillClosesTheLink() {
        val clock = { System.nanoTime() / 1_000_000 }
        val links = Links().apply { nearbyActive = false }
        val remote = Remote(hub(links, FlareGate(clock, linkFrames = 20)))
        repeat(20) { remote.send(MeshFrames.FLARE_STOP, ByteArray(10)) }
        Thread.sleep(200)
        assertFalse(remote.peer.isClosed)
        remote.send(MeshFrames.FLARE_STOP, ByteArray(10))
        waitFor { remote.peer.isClosed }
    }

    @Test fun anActivePhoneTakesTheNewTypesAndOtherUnknownTypesStillCloseTheLink() {
        val links = Links()
        val remote = Remote(hub(links))
        valid.forEach { (type, size) -> remote.send(type, ByteArray(size)) }
        waitFor { links.frames.size == valid.size }
        assertEquals(valid.keys.toList(), links.frames.map { it.second })
        assertEquals(listOf(remote.peer.number), links.ups)
        remote.send(40, ByteArray(8))
        waitFor { remote.peer.isClosed }
        waitFor { links.downs == listOf(remote.peer.number) }
    }

    @Test fun aWrongFlareLengthClosesTheLink() {
        for ((type, size) in listOf(MeshFrames.FLARE_OFFER to 30, MeshFrames.FLARE_WANT to 12, MeshFrames.FLARE_CHUNK to 16_395, MeshFrames.FLARE_HEAD to 160, MeshFrames.FLARE_STOP to 11)) {
            val remote = Remote(hub(Links()))
            remote.send(type, ByteArray(size))
            waitFor { remote.peer.isClosed }
        }
    }

    // ---- 4: gate verdicts.

    @Test fun theMessageGateDoesNotCountFlareFrames() {
        val links = Links()
        val remote = Remote(hub(links, messageFrames = 4))
        repeat(100) { remote.send(MeshFrames.FLARE_CHUNK, chunk(100)) }
        repeat(3) { remote.send(MeshFrames.ENVELOPE, envelope()) }
        waitFor { messages.size == 3 }
        assertFalse(remote.peer.isClosed)
        assertEquals(100, links.frames.size)
    }

    @Test fun theSharedAllowanceRunningOutBlamesNobody() {
        for (active in listOf(true, false)) {
            val clock = { System.nanoTime() / 1_000_000 }
            val links = Links().apply { nearbyActive = active }
            val hub = hub(links, FlareGate(clock, linkFrames = 10, phoneFrames = 16))
            val a = Remote(hub); val b = Remote(hub); val c = Remote(hub)
            repeat(8) { a.send(MeshFrames.FLARE_OFFER, offer()); b.send(MeshFrames.FLARE_OFFER, offer()) }
            Thread.sleep(300)
            assertTrue(links.overloads.isEmpty())
            c.send(MeshFrames.FLARE_OFFER, offer())
            c.send(MeshFrames.ENVELOPE, envelope())
            waitFor { messages.any { it.first == c.peer.number } }
            assertEquals(listOf(c.peer.number), links.overloads)
            assertTrue(links.frames.none { it.first == c.peer.number })
            assertFalse(c.peer.isClosed)
            // The message path goes on as before: the host's acknowledgement is written.
            c.peer.send(MeshFrames.ACK, ByteArray(9))
            waitFor { c.of(MeshFrames.ACK).isNotEmpty() }
            messages.clear()
        }
    }

    @Test fun aFullCallbackQueueReportsOverloadAndKeepsReading() {
        val links = Links().apply { room = false }
        val remote = Remote(hub(links))
        remote.send(MeshFrames.FLARE_OFFER, offer())
        remote.send(MeshFrames.ENVELOPE, envelope())
        waitFor { messages.isNotEmpty() }
        assertEquals(listOf(remote.peer.number), links.overloads)
        assertFalse(remote.peer.isClosed)
    }

    // ---- 5: message priority.

    @Test fun aMessageWaitsForNoMoreThanTheChunkBeingWritten() {
        val links = Links()
        val remote = Remote(hub(links))
        remote.gate.delayMs = 150
        repeat(4) { remote.peer.sendFlare(it.toLong(), "o", 0, typed(chunk())) }
        Thread.sleep(50) // the first chunk is being written
        remote.peer.send(MeshFrames.ENVELOPE, envelope())
        waitFor { remote.of(MeshFrames.FLARE_CHUNK).size == 4 }
        val order = remote.received.filter { it.type != MeshFrames.HELLO && it.type != MeshFrames.KEEPALIVE }.map { it.type }
        assertEquals("after at most the chunk in progress", 1, order.indexOf(MeshFrames.ENVELOPE))
        waitFor { links.written.size == 4 }
    }

    @Test fun twoStuckFlareWritesLeaveBothMessageWorkersFree() {
        val hub = hub(Links())
        val a = Remote(hub); val b = Remote(hub); val c = Remote(hub)
        for (r in listOf(a, b)) { r.gate.stickOn = setOf(MeshFrames.FLARE_CHUNK); r.peer.sendFlare(1, "o", 0, typed(chunk())) }
        waitFor { a.gate.stuckSince > 0 && b.gate.stuckSince > 0 }
        a.peer.send(MeshFrames.ENVELOPE, envelope()); b.peer.send(MeshFrames.ENVELOPE, envelope())
        val sent = System.currentTimeMillis()
        repeat(20) { c.peer.send(MeshFrames.ENVELOPE, envelope()) }
        waitFor { c.of(MeshFrames.ENVELOPE).size == 20 }
        assertTrue("written promptly", System.currentTimeMillis() - sent < 2_000)
        assertEquals("A's waits, holding no worker", 1, a.peer.queuedMessages().first)
        a.gate.release(); b.gate.release()
        waitFor { a.of(MeshFrames.ENVELOPE).size == 1 && b.of(MeshFrames.ENVELOPE).size == 1 }
    }

    @Test fun threeStuckFlareWritersDoNotStarveAFourth() {
        val links = Links()
        val hub = hub(links)
        val stuck = List(3) { Remote(hub).also { r -> r.gate.stickOn = setOf(MeshFrames.FLARE_CHUNK); r.peer.sendFlare(1, "o", 0, typed(chunk())) } }
        waitFor { stuck.all { it.gate.stuckSince > 0 } }
        val fourth = Remote(hub)
        fourth.peer.sendFlare(2, "o", 0, typed(chunk()))
        waitFor(2_000) { fourth.of(MeshFrames.FLARE_CHUNK).size == 1 }
        // Cancelling removes what is queued behind a stuck frame and reports each.
        stuck[0].peer.sendFlare(3, "p", 1, typed(chunk())); stuck[0].peer.sendFlare(4, "p", 1, typed(chunk())); stuck[0].peer.sendFlare(5, "q", 0, typed(chunk()))
        stuck[0].peer.cancelFlare("p", 1)
        assertEquals(listOf(3L, 4L), links.dropped)
        stuck[0].peer.cancelFlare()
        assertEquals(listOf(3L, 4L, 5L), links.dropped)
    }

    @Test fun noMessageIsLostBetweenSendingAndTheTokenBeingFreed() {
        val links = Links()
        val hub = hub(links)
        val remote = Remote(hub)
        // The hub refuses a message when its 128 drain tasks are full, for the outbox to retry. This test has no outbox,
        // so it keeps clear of that limit, which a busy computer can otherwise reach.
        val drains = MeshHub::class.java.getDeclaredField("writes").apply { isAccessible = true }.get(hub) as java.util.concurrent.ThreadPoolExecutor
        var sent = 0
        repeat(1_500) { round ->
            // The holder is in turn a message drain and a Flare writer.
            if (round % 2 == 0) remote.peer.sendFlare(round.toLong(), "o", 0, typed(ByteArray(11)))
            remote.peer.send(MeshFrames.ENVELOPE, envelope()); sent++
            if (round % 3 == 0) Thread.yield()
            if (round % 2 == 1) { remote.peer.send(MeshFrames.ACK, ByteArray(9)) }
            waitFor { drains.queue.size < 64 && remote.peer.queuedMessages().first < 8 && links.written.size >= round / 2 }
        }
        waitFor(20_000) { remote.of(MeshFrames.ENVELOPE).size == sent && remote.of(MeshFrames.FLARE_CHUNK).size == 750 }
        assertEquals(0 to 0, remote.peer.queuedMessages())
    }

    @Test fun messageQueuesStayBounded() {
        val hub = hub(Links())
        val remotes = List(5) { Remote(hub).also { r -> r.gate.stickOn = setOf(MeshFrames.FLARE_CHUNK); r.peer.sendFlare(1, "o", 0, typed(chunk())) } }
        waitFor { remotes.all { it.gate.stuckSince > 0 } }
        val first = remotes[0].peer
        repeat(100) { first.send(MeshFrames.ENVELOPE, envelope(), "same") }
        assertEquals("a repeat of a key is not queued twice", 1, first.queuedMessages().first)
        repeat(100) { first.send(MeshFrames.ENVELOPE, envelope(), "k$it") }
        assertEquals(32, first.queuedMessages().first)
        remotes.drop(1).forEach { r -> repeat(100) { i -> r.peer.send(MeshFrames.ENVELOPE, ByteArray(60_000), "big$i") } }
        remotes.forEach { r -> val (frames, bytes) = r.peer.queuedMessages(); assertTrue(frames <= 32 && bytes <= 1024 * 1024) }
        val (frames, bytes) = hub.queuedMessages()
        assertTrue("$frames frames, $bytes bytes", frames <= 128 && bytes <= 8 * 1024 * 1024)
        assertFalse("a refused message leaves no in-flight mark", first.consumeAck("k99"))
        remotes.forEach { it.gate.release() }
        waitFor { hub.queuedMessages() == (0 to 0) }
    }

    @Test fun aRefusedDrainTaskTakesItsMessageBackForTheOutboxToRetry() {
        val hub = hub(Links())
        val remote = Remote(hub)
        val field = MeshHub::class.java.getDeclaredField("writes").apply { isAccessible = true }
        val real = field.get(hub) as java.util.concurrent.ThreadPoolExecutor
        val full = java.util.concurrent.ThreadPoolExecutor(1, 1, 0, TimeUnit.MILLISECONDS, java.util.concurrent.SynchronousQueue<Runnable>()).apply { shutdown() }
        field.set(hub, full)
        remote.peer.send(MeshFrames.ENVELOPE, envelope(), "k")
        assertEquals(0 to 0, remote.peer.queuedMessages())
        assertEquals(0 to 0, hub.queuedMessages())
        field.set(hub, real)
        remote.peer.send(MeshFrames.ENVELOPE, envelope(), "k")
        waitFor { remote.of(MeshFrames.ENVELOPE).size == 1 }
    }

    /** Takes about 25 seconds: the watchdog runs every 5 seconds in real time. */
    @Test fun aStuckWriteClosesOnlyItsOwnLinkInItsOwnTime() {
        val links = Links()
        val hub = hub(links)
        val flare = Remote(hub); val message = Remote(hub); val healthy = Remote(hub)
        flare.gate.stickOn = setOf(MeshFrames.FLARE_CHUNK); message.gate.stickOn = setOf(MeshFrames.ENVELOPE)
        flare.peer.sendFlare(1, "o", 0, typed(chunk()))
        message.peer.send(MeshFrames.ENVELOPE, envelope())
        waitFor { flare.gate.stuckSince > 0 && message.gate.stuckSince > 0 }
        val flareStarted = flare.gate.stuckSince; val messageStarted = message.gate.stuckSince
        waitFor(15_000) { flare.closedByHub > 0 } // set once the stream is closed, after the flag
        assertTrue("${flare.closedByHub - flareStarted}", flare.closedByHub - flareStarted in 7_900..13_500)
        assertFalse(message.peer.isClosed)
        waitFor(20_000) { message.closedByHub > 0 }
        assertTrue("${message.closedByHub - messageStarted}", message.closedByHub - messageStarted in 19_900..25_500)
        assertFalse(healthy.peer.isClosed)
        waitFor { links.downs.size == 2 }
    }

    // ---- 9 and 11.

    @Test fun helloIsUnchangedWithFlareActive() {
        val hub = hub(Links())
        val remote = Remote(hub)
        val hello = remote.received.first()
        assertEquals(MeshFrames.HELLO, hello.type)
        assertEquals(24, hello.bytes.size)
        assertArrayEquals(hub.identity.current(), hello.bytes.copyOfRange(0, MeshFrames.ID_BYTES))
        Thread.sleep(300)
        assertEquals("nothing else is sent by the link layer", 1, remote.received.size)
    }

    @Test fun aLargestMessageAndALargestChunkShareALink() {
        val links = Links()
        val hub = hub(links)
        val remote = Remote(hub)
        val message = ByteArray(MeshFrames.MAX_FRAME - 1) { (it % 251).toByte() }
        val piece = ByteArray(16_394) { (it % 241).toByte() }
        remote.peer.sendFlare(1, "o", 0, typed(piece))
        remote.peer.send(MeshFrames.ENVELOPE, message)
        waitFor { remote.of(MeshFrames.ENVELOPE).size == 1 && remote.of(MeshFrames.FLARE_CHUNK).size == 1 }
        assertArrayEquals(message, remote.of(MeshFrames.ENVELOPE).single().bytes)
        assertArrayEquals(piece, remote.of(MeshFrames.FLARE_CHUNK).single().bytes)
        remote.send(MeshFrames.FLARE_CHUNK, piece)
        remote.send(MeshFrames.ENVELOPE, message)
        waitFor { messages.isNotEmpty() && links.frames.isNotEmpty() }
        assertArrayEquals(piece, links.frames.single().third)
    }

    // ---- 4: the gate on its own.

    @Test fun theGateCountsEachLinkAndThePhoneSeparately() {
        var now = 0L
        val gate = FlareGate({ now }, linkFrames = 3, linkBytes = 1_000, phoneFrames = 5, phoneBytes = 10_000)
        repeat(3) { assertEquals(FlareGate.Verdict.Ok, gate.charge(1, 10)) }
        assertEquals(FlareGate.Verdict.LinkOver, gate.charge(1, 10))
        assertEquals(FlareGate.Verdict.LinkOver, gate.charge(2, 1_001))
        repeat(2) { assertEquals(FlareGate.Verdict.Ok, gate.charge(3, 10)) }
        assertEquals(FlareGate.Verdict.SharedOver, gate.charge(3, 10))
        now = 60_000
        assertEquals(FlareGate.Verdict.Ok, gate.charge(1, 10))
        gate.forget(1)
        assertEquals("the phone-wide allowance is not given back", FlareGate.Verdict.Ok, gate.charge(4, 10))
    }

    @Test fun theGateTakesTheSpecifiedWorstCase() {
        val gate = FlareGate({ 0L })
        // Forty largest flares a minute on one link: a head and sixteen chunks each.
        repeat(40) {
            assertEquals(FlareGate.Verdict.Ok, gate.charge(1, 160))
            repeat(15) { assertEquals(FlareGate.Verdict.Ok, gate.charge(1, 16_395)) }
            assertEquals(FlareGate.Verdict.Ok, gate.charge(1, 10_251))
        }
    }
}
