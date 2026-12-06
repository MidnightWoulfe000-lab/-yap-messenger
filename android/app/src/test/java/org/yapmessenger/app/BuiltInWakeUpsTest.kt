package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.io.IOException

class BuiltInWakeUpsTest {
    @Test fun topicsAreLongUrlSafeAndDifferentEachTime() {
        val a = WakeTopic.generate(); val b = WakeTopic.generate()
        assertTrue(a.length >= WakeTopic.MIN_LENGTH)
        assertTrue(a.all { it.isLetterOrDigit() && it.code < 128 })
        assertNotEquals(a, b)
        assertTrue(WakeTopic.isValid(a))
        assertFalse(WakeTopic.isValid("short"))
        assertFalse(WakeTopic.isValid("a".repeat(40) + "/x"))
        assertFalse(WakeTopic.isValid("a".repeat(65)))
    }

    @Test fun addressesAreBuiltFromServerAndTopic() {
        assertEquals("https://ntfy.sh/abc", WakeTopic.pushUrl("https://ntfy.sh", "abc"))
        assertEquals("https://ntfy.sh/abc", WakeTopic.pushUrl("https://ntfy.sh/", "abc"))
        assertEquals("https://ntfy.sh/abc/json?since=1700000000", WakeTopic.streamUrl("https://ntfy.sh", "abc", "1700000000"))
    }

    @Test fun streamLinesAreToldApart() {
        assertEquals(NtfyEvent.Open, parseNtfyLine("""{"id":"a","time":1,"event":"open","topic":"t"}"""))
        assertEquals(NtfyEvent.Keepalive, parseNtfyLine("""{"id":"b","event":"keepalive"}"""))
        assertEquals(NtfyEvent.Message("c1"), parseNtfyLine("""{"id":"c1","event":"message","message":"triggered"}"""))
        assertEquals(NtfyEvent.Other, parseNtfyLine(""))
        assertEquals(NtfyEvent.Other, parseNtfyLine("1f4"))
        assertEquals(NtfyEvent.Other, parseNtfyLine("{broken"))
        assertEquals(NtfyEvent.Other, parseNtfyLine("""{"event":"poll_request"}"""))
    }

    @Test fun backoffDoublesFromFiveSecondsToFiveMinutes() {
        assertEquals(listOf(5_000L, 10_000L, 20_000L, 40_000L, 80_000L, 160_000L, 300_000L, 300_000L), (1..8).map { WakeTopic.backoffMs(it) })
        assertEquals(5_000L, WakeTopic.backoffMs(0))
    }

    @Test fun defaultIsBuiltInWithoutADistributorAndUnifiedPushWithOne() {
        assertSame(BuiltInWakeUps, WakeUps.defaultFor(false))
        assertSame(UnifiedPushWakeUps, WakeUps.defaultFor(true))
        assertTrue(WakeUps.all.any { it.id == "built_in" })
        assertSame(BuiltInWakeUps, WakeUps.of("built_in"))
    }

    private val config = BuiltInConfig("t".repeat(40), viaTor = false)

    @Test fun aMessageWakesOnceAndAdvancesSince() {
        val seen = mutableListOf<String>()
        var woken = 0
        val answers = ArrayDeque<Any?>(listOf("m1", null, "m2"))
        val loop = WakeLoop(config = { config }, source = { WakeSource { _, since, _ -> seen += since; answers.removeFirst() as String? } },
            onMessage = { woken++ }, seconds = { 1_700_000_000 }, log = {})
        assertEquals(0L, loop.step())        // message: ask again at once
        assertEquals(1_000L, loop.step())    // quiet round: short pause
        assertEquals(0L, loop.step())
        assertEquals(2, woken)
        assertEquals(listOf("1700000000", "m1", "m1"), seen)
    }

    @Test fun errorsBackOffAndASuccessStartsOver() {
        var fail = true
        val loop = WakeLoop(config = { config }, source = { WakeSource { _, _, _ -> if (fail) throw IOException("x") else null } },
            onMessage = {}, log = {})
        assertEquals(listOf(5_000L, 10_000L, 20_000L), (1..3).map { loop.step() })
        fail = false
        assertEquals(1_000L, loop.step())
        fail = true
        assertEquals(5_000L, loop.step())
        loop.step()
        loop.nudge()
        assertEquals(5_000L, loop.step())
    }

    @Test fun aNewTopicStartsFromNowAndNoConfigStops() {
        var current: BuiltInConfig? = config
        val seen = mutableListOf<String>()
        var now = 100L
        val loop = WakeLoop(config = { current }, source = { WakeSource { _, since, _ -> seen += since; "m$now" } },
            onMessage = {}, seconds = { now }, log = {})
        loop.step()
        now = 200
        current = config.copy(topic = "u".repeat(40))
        loop.step()
        assertEquals(listOf("100", "200"), seen)
        current = null
        assertEquals(-1L, loop.step())
    }

    @Test fun errorsNeverCarryTheTopic() {
        val messages = mutableListOf<String>()
        val loop = WakeLoop(config = { config }, source = { WakeSource { _, _, _ -> throw IOException("UnknownHostException") } },
            onMessage = {}, log = { messages += it })
        loop.step()
        assertTrue(messages.none { it.contains(config.topic) })
    }

    @Test fun theTorSourceAsksTheNativeOperationAndReadsItsAnswer() {
        val asked = mutableListOf<JSONObject>()
        val source = TorWakeSource { op, args -> assertEquals("internet_listen", op); asked += args; JSONObject().put("message", true).put("id", "z9") }
        assertEquals("z9", source.listen(config.copy(torDir = File("tor")), "123", 5_000))
        assertEquals("https://ntfy.envs.net/${config.topic}", asked.single().getString("url"))
        assertEquals("123", asked.single().getString("since"))
        val quiet = TorWakeSource { _, _ -> JSONObject().put("message", false) }
        assertNull(quiet.listen(config.copy(torDir = File("tor")), "123", 5_000))
    }
}
