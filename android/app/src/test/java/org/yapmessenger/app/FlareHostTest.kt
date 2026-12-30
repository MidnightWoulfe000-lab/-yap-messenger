package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/** The control lane, the bounded workers and the media shapes (flare engine specification 3, 5.2 and 6.2 item 12). */
class FlareHostTest {
    private val off = FlareSwitches(flareOn = true, enhanced = false, nearbyOn = false, internetOn = true)
    private val on = off.copy(nearbyOn = true)

    private fun FlareLane.types() = takeControl().map { it.json.getString("type") }

    @Test fun theStoredHiddenListGoesInBeforeTheStoredSettings() {
        val lane = FlareLane()
        assertFalse("nothing before the start", lane.change { it.copy(nearbyOn = true) })
        lane.start(on, JSONObject().put("entries", org.json.JSONArray()))
        assertEquals(listOf("hidden_load", "settings"), lane.types())
        assertTrue(lane.types().isEmpty())
    }

    @Test fun mergedChangesKeepEveryClearing() {
        val lane = FlareLane()
        lane.start(on, null); lane.takeControl()
        lane.change { it.copy(flareOn = false) }
        lane.change { it.copy(flareOn = true) }
        lane.change { it.copy(enhanced = true) }
        lane.change { it.copy(enhanced = false) }
        val settings = lane.takeControl().single().json
        assertTrue(settings.getBoolean("flare_on"))
        assertFalse(settings.getBoolean("enhanced"))
        assertEquals(63, settings.getInt("flags"))
        lane.change { it.copy(nearbyOn = false) }
        assertEquals(FlareFlags.CLEAR_NEARBY or FlareFlags.NEW_SESSION, lane.takeControl().single().json.getInt("flags"))
        lane.hideMeNow()
        val hidden = lane.takeControl().single().json
        assertFalse(hidden.getBoolean("flare_on"))
        assertEquals(FlareFlags.HIDE_ME_NOW, hidden.getInt("flags"))
    }

    @Test fun controlGoesFirstAndAClearingDropsFramesQueuedBeforeIt() {
        val lane = FlareLane()
        lane.start(on, null); lane.takeControl()
        lane.linkUp(1, "wifi")
        assertTrue(lane.frame(1, 32, ByteArray(29)))
        assertEquals(listOf("link_up"), lane.types())
        lane.change { it.copy(nearbyOn = false) }
        lane.change { it.copy(nearbyOn = true) }
        assertTrue(lane.frame(1, 33, ByteArray(13)))
        lane.takeControl()
        assertEquals(33, lane.takeFrame()!!.json.getInt("frame_type"))
        assertNull(lane.takeFrame())
    }

    @Test fun aFullFrameQueueSetsOverloadOnceAndReportsForClosedLinksAreIgnored() {
        val lane = FlareLane()
        lane.start(on, null); lane.linkUp(1, "wifi"); lane.takeControl()
        repeat(64) { assertTrue(lane.frame(1, 36, ByteArray(10))) }
        repeat(3) { assertFalse(lane.frame(1, 36, ByteArray(10))) }
        assertEquals(listOf("overload"), lane.types())
        for (frame in 1L..6L) lane.written(1, frame, 1, true)
        assertEquals("one report a credit", 4, lane.takeControl().size)
        lane.linkDown(1)
        assertEquals(0, lane.queuedFrames())
        lane.written(1, 9, 1, true); lane.dropped(1, 10)
        assertEquals(listOf("link_down"), lane.types())
        lane.written(1, 11, 1, true); lane.overload(1)
        assertTrue(lane.types().isEmpty())
        assertFalse(lane.frame(1, 36, ByteArray(10)))
    }

    @Test fun linksThatComeAndGoUnheardCostNothing() {
        val lane = FlareLane()
        lane.start(on, null); lane.takeControl()
        for (link in 1L..1_000L) { lane.linkUp(link, "wifi"); lane.frame(link, 36, ByteArray(10)); lane.overload(link); lane.linkDown(link) }
        assertEquals(0, lane.recordCount())
        assertEquals(0, lane.queuedFrames())
    }

    // ---- Inspection ownership (section 3).

    @Test fun twoStuckCallsPauseTheWorkerUntilOneReturns() {
        val pauses = CopyOnWriteArrayList<Boolean>()
        val worker = FlareWorker("test-inspector", 4, 200, pauses::add)
        val release = List(2) { CountDownLatch(1) }
        val outcomes = CopyOnWriteArrayList<Pair<Int, FlareWorker.Outcome<Int>>>()
        val aborted = AtomicInteger()
        fun waitFor(condition: () -> Boolean) { val until = System.currentTimeMillis() + 5_000; while (!condition()) { check(System.currentTimeMillis() < until); Thread.sleep(5) } }
        val started = System.currentTimeMillis()
        worker.submit({ onAbort -> onAbort { aborted.incrementAndGet() }; release[0].await(); 1 }) { outcomes += 1 to it }
        waitFor { outcomes.size == 1 }
        assertTrue(outcomes[0].second is FlareWorker.Outcome.Failed)
        assertTrue(System.currentTimeMillis() - started >= 200)
        waitFor { aborted.get() == 1 }
        assertEquals(1, worker.stuck); assertFalse(worker.isPaused)
        worker.submit({ release[1].await(); 2 }) { outcomes += 2 to it }
        (3..6).forEach { n -> worker.submit({ n }) { outcomes += n to it } }
        waitFor { outcomes.size == 6 }
        assertTrue(outcomes.single { it.first == 2 }.second is FlareWorker.Outcome.Failed)
        assertTrue(outcomes.filter { it.first > 2 }.all { it.second is FlareWorker.Outcome.Paused })
        assertEquals(listOf(true), pauses)
        worker.submit({ 7 }) { outcomes += 7 to it }
        assertTrue("nothing is dispatched while paused", outcomes.last().second is FlareWorker.Outcome.Paused)
        assertTrue(Thread.getAllStackTraces().keys.count { it.name == "test-inspector" } <= 3)
        release[0].countDown()
        waitFor { pauses == listOf(true, false) }
        worker.submit({ 8 }) { outcomes += 8 to it }
        waitFor { outcomes.size == 8 }
        assertEquals(8, (outcomes.last().second as FlareWorker.Outcome.Done).value)
        assertEquals("the late successes are never reported", 8, outcomes.size)
        release[1].countDown()
        waitFor { worker.stuck == 0 }
        assertEquals(8, outcomes.size)
        worker.close()
    }

    @Test fun aThrowingCallFailsAndTheWorkerGoesOn() {
        val worker = FlareWorker("test-thumbnail", 8, 5_000)
        val outcomes = java.util.concurrent.LinkedBlockingQueue<FlareWorker.Outcome<Int>>()
        worker.submit<Int>({ error("hostile") }) { outcomes += it }
        worker.submit({ 2 }) { outcomes += it }
        assertTrue(outcomes.poll(5, TimeUnit.SECONDS) is FlareWorker.Outcome.Failed)
        assertEquals(2, (outcomes.poll(5, TimeUnit.SECONDS) as FlareWorker.Outcome.Done).value)
        worker.close()
    }

    @Test fun theStoreCapLeavesRoomForCopiesAndStuckCalls() {
        assertEquals(64L * 1024 * 1024 / 2 - 512_000, FlareHost.storeCap(256L * 1024 * 1024))
        assertTrue(2 * FlareHost.storeCap(8L * 1024 * 1024 * 1024) + 512_000 <= 204_800_000)
    }

    // ---- Photo shapes.

    private fun riff(vararg chunks: Pair<String, ByteArray>): ByteArray {
        val body = java.io.ByteArrayOutputStream().apply {
            write("WEBP".toByteArray())
            for ((name, data) in chunks) {
                write(name.toByteArray()); repeat(4) { write(data.size shr (8 * it)) }; write(data); if (data.size % 2 == 1) write(0)
            }
        }.toByteArray()
        return "RIFF".toByteArray() + ByteArray(4) { (body.size shr (8 * it)).toByte() } + body
    }

    @Test fun aWebpWithAProfileBecomesTheSimpleForm() {
        val picture = byteArrayOf(1, 2, 3)
        val plain = FlareProbe.plainPhoto(riff("VP8X" to ByteArray(10), "ICCP" to ByteArray(5), "VP8 " to picture))!!
        assertArrayEquals(riff("VP8 " to picture), plain)
        assertNull("lossless is refused", FlareProbe.plainPhoto(riff("VP8L" to picture)))
        assertNull("animation is refused", FlareProbe.plainPhoto(riff("VP8X" to ByteArray(10), "ANIM" to ByteArray(6))))
        assertNull(FlareProbe.plainPhoto(ByteArray(40)))
    }

    private fun bytes(vararg values: Int) = ByteArray(values.size) { values[it].toByte() }

    @Test fun aJpegLosesItsMetadataSegmentsAndProgressiveIsRefused() {
        val start = bytes(0xFF, 0xD8)
        val app0 = bytes(0xFF, 0xE0, 0, 3, 7)
        val exif = bytes(0xFF, 0xE1, 0, 4, 1, 2)
        val profile = bytes(0xFF, 0xE2, 0, 3, 9)
        val table = bytes(0xFF, 0xDB, 0, 3, 0)
        val frame = bytes(0xFF, 0xC0, 0, 3, 8)
        val scan = bytes(0xFF, 0xDA, 0, 3, 1, 0x55, 0xFF, 0x00, 0xFF, 0xD0, 0x11, 0xFF, 0xD9)
        val plain = FlareProbe.plainPhoto(start + app0 + exif + profile + table + frame + scan + bytes(1, 2, 3))!!
        assertArrayEquals(start + app0 + table + frame + scan, plain)
        assertNull(FlareProbe.plainPhoto(start + table + bytes(0xFF, 0xC2, 0, 3, 8) + scan))
        assertNull("no end marker", FlareProbe.plainPhoto(start + table + frame + scan.copyOf(scan.size - 2)))
    }
}
