package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class NostrSpeedTest {
    private fun transport(
        calls: CopyOnWriteArrayList<String>,
        native: (String, JSONObject) -> JSONObject,
        afterStored: (String) -> Unit = {},
        stored: (String) -> Unit = {},
        hold: (Boolean) -> Unit = {},
        logs: CopyOnWriteArrayList<String> = CopyOnWriteArrayList(),
        wall: () -> Long = { 0L },
    ) = NostrTransport(
        directory = File("unused"), enabled = { true }, foreground = { true },
        expected = { _, _ -> emptyList() }, deliver = { true },
        stored = stored, afterStored = afterStored, hold = hold,
        log = { logs.add(it) }, encode = { "x" }, elapsed = { 0L }, wall = wall,
        native = { op, args -> calls.add(op); native(op, args) },
    )

    @Test fun theWakeUpGoesWhenTheFirstRelayHasItAndStoredWhenTheSecondDoes() {
        val calls = CopyOnWriteArrayList<String>()
        val order = CopyOnWriteArrayList<String>()
        val done = CountDownLatch(1)
        val t = transport(calls, { op, args ->
            when (op) {
                "internet_post_start" -> JSONObject().put("id", 7)
                else -> {
                    val target = args.getInt("target")
                    order.add("wait$target")
                    JSONObject().put("stored", target).put("tried", target).put("finished", false)
                        .put("first_ms", 400).put("second_ms", 900).put("ready_ms", 0)
                }
            }
        }, afterStored = { order.add("wake:$it") }, stored = { order.add("stored:$it"); done.countDown() })
        t.offer(ByteArray(100), "k1", "friend-1")
        assertTrue(done.await(5, TimeUnit.SECONDS))
        // The wake-up is sent between the wait for one relay and the wait for two.
        assertEquals(listOf("wait1", "wake:friend-1", "wait2", "stored:k1"), order.toList())
        t.close()
    }

    @Test fun oneRelayOnlyStillWakesButIsRetriedLaterNotCountedAsStored() {
        val calls = CopyOnWriteArrayList<String>()
        val woke = CountDownLatch(1)
        val logs = CopyOnWriteArrayList<String>()
        val finished = CountDownLatch(1)
        val t = transport(calls, { op, _ ->
            if (op == "internet_post_start") JSONObject().put("id", 1)
            else JSONObject().put("stored", 1).put("tried", 3).put("finished", true).also { finished.countDown() }
        }, afterStored = { woke.countDown() }, stored = { throw AssertionError("one relay is not enough") }, logs = logs)
        t.offer(ByteArray(100), "k1", "friend-1")
        assertTrue(woke.await(5, TimeUnit.SECONDS))
        assertTrue(finished.await(5, TimeUnit.SECONDS))
        Thread.sleep(200)
        assertTrue(logs.any { it.contains("will retry") })
        t.close()
    }

    @Test fun anErrorFromNativeIsAFailureNotAStore() {
        val calls = CopyOnWriteArrayList<String>()
        val logs = CopyOnWriteArrayList<String>()
        val t = transport(calls, { op, _ ->
            if (op == "internet_post_start") JSONObject().put("id", 1)
            else JSONObject().put("stored", 0).put("finished", true).put("error", "tor is not available yet")
        }, stored = { throw AssertionError("nothing was stored") }, logs = logs)
        t.offer(ByteArray(100), "k1", "friend-1")
        val deadline = System.nanoTime() + 5_000_000_000
        while (logs.none { it.startsWith("post failed") } && System.nanoTime() < deadline) Thread.sleep(20)
        assertTrue(logs.any { it.startsWith("post failed") })
        t.close()
    }

    @Test fun theProcessorIsHeldWhilePostsAreInFlightAndLetGoAfter() {
        val states = CopyOnWriteArrayList<Boolean>()
        val release = CountDownLatch(1)
        val done = CountDownLatch(1)
        val t = transport(CopyOnWriteArrayList(), { op, _ ->
            if (op == "internet_post_start") JSONObject().put("id", 1)
            else { release.await(5, TimeUnit.SECONDS); JSONObject().put("stored", 2).put("finished", true) }
        }, hold = { states.add(it) }, stored = { done.countDown() })
        t.offer(ByteArray(100), "k1")
        assertTrue(t.busy)
        assertEquals(listOf(true), states.toList())
        release.countDown()
        assertTrue(done.await(5, TimeUnit.SECONDS))
        val deadline = System.nanoTime() + 5_000_000_000
        while (t.busy && System.nanoTime() < deadline) Thread.sleep(10)
        assertFalse(t.busy)
        assertEquals(listOf(true, false), states.toList())
        t.close()
    }

    @Test fun anEnvelopeNamesItsLabelAndHourAtTheDocumentedOffsets() {
        val raw = ByteArray(80)
        for (i in 22 until 38) raw[i] = (i - 21).toByte()
        val created = 7L * 3_600_000L + 123
        java.nio.ByteBuffer.wrap(raw, 54, 8).putLong(created)
        val (label, hour) = envelopeLabel(raw)!!
        assertEquals("0102030405060708090a0b0c0d0e0f10", label)
        assertEquals(7L, hour)
        assertNull(envelopeLabel(ByteArray(40)))
    }

    @Test fun relaysAreWarmedOnlyForTheCurrentHourAndOnlyOnceAWhile() {
        val calls = CopyOnWriteArrayList<String>()
        val warmed = CountDownLatch(1)
        val hourMs = 3_600_000L
        var now = 7 * hourMs + 5
        val t = transport(calls, { op, args ->
            when (op) {
                "internet_post_start" -> JSONObject().put("id", 1)
                "internet_warm" -> { assertEquals(1, args.getJSONArray("labels").length()); warmed.countDown(); JSONObject().put("opened", 3).put("ms", 5) }
                else -> JSONObject().put("stored", 2).put("finished", true)
            }
        }, wall = { now })
        val raw = ByteArray(80)
        java.nio.ByteBuffer.wrap(raw, 54, 8).putLong(now)
        t.offer(raw, "k1", "friend-1")
        t.warmFor("unknown-friend")
        assertFalse(calls.contains("internet_warm"))
        t.warmFor("friend-1")
        assertTrue(warmed.await(5, TimeUnit.SECONDS))
        // Asking again at once does nothing.
        t.warmFor("friend-1")
        Thread.sleep(100)
        assertEquals(1, calls.count { it == "internet_warm" })
        // In a later hour the old label is no use.
        now += hourMs
        t.warmFor("friend-1")
        Thread.sleep(100)
        assertEquals(1, calls.count { it == "internet_warm" })
        assertNotNull(t)
        t.close()
    }

    @Test fun chatsAreOrderedBySendersTimeAndTiesKeepArrivalOrder() {
        data class M(val arrived: Int, val sent: Long)
        val arrival = listOf(M(1, 100), M(2, 300), M(3, 200), M(4, 200), M(5, 50))
        assertEquals(listOf(5, 1, 3, 4, 2), inSentOrder(arrival) { it.sent }.map { it.arrived })
        assertEquals(emptyList<M>(), inSentOrder(emptyList<M>()) { it.sent })
    }
}
