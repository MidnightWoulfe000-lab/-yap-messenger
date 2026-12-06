package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class NostrParallelTest {
    @Test fun theRelayPostDoesNotWaitForASlowDirectAttempt() {
        val posted = CountDownLatch(1)
        val directStarted = CountDownLatch(1)
        val releaseDirect = CountDownLatch(1)
        val acknowledged = CopyOnWriteArrayList<String>()
        val handed = CountDownLatch(1)
        val transport = NostrTransport(
            directory = File("unused"), enabled = { true }, foreground = { true },
            expected = { _, _ -> emptyList() }, deliver = { true },
            stored = { acknowledged.add("relay:$it"); posted.countDown() },
            direct = { _, _ -> directStarted.countDown(); releaseDirect.await(10, TimeUnit.SECONDS); true },
            handedOver = { acknowledged.add("direct:$it"); handed.countDown() },
            log = {}, encode = { "x" }, elapsed = { 0L }, wall = { 0L },
            native = { op, _ -> if (op == "internet_post_start") JSONObject().put("id", 1) else JSONObject().put("stored", 3).put("tried", 3).put("finished", true) },
        )
        transport.offer(ByteArray(100), "k1", "friend-1")
        assertTrue("the relay post finished while direct was still blocked", posted.await(5, TimeUnit.SECONDS))
        assertTrue(directStarted.await(5, TimeUnit.SECONDS))
        releaseDirect.countDown()
        assertTrue(handed.await(5, TimeUnit.SECONDS))
        assertEquals(setOf("relay:k1", "direct:k1"), acknowledged.toSet())
        transport.close()
    }
}
