package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class DirectTransportTest {
    private val day = 86_400_000L
    private val friend = "friend-1"

    @Test fun theIsoWeekFollowsTheRulesAtTheEdgesOfAYear() {
        // 2026-12-06 is a Sunday: still week 49. Monday 28 December starts week 53, which runs into January.
        assertEquals("2026-W49", isoWeek(utc(2026, 12, 6)))
        assertEquals("2026-W50", isoWeek(utc(2026, 12, 7)))
        assertEquals("2026-W53", isoWeek(utc(2026, 12, 28)))
        assertEquals("2026-W53", isoWeek(utc(2027, 1, 3)))
        assertEquals("2027-W01", isoWeek(utc(2027, 1, 4)))
    }

    @Test fun aNewWeekOrANewGenerationIsANewOnionName() {
        assertEquals("yap-2026w49-g0", onionNickname("2026-W49", 0))
        assertEquals("yap-2026w49-g1", onionNickname("2026-W49", 1))
        assertEquals("yap-2026w50-g1", onionNickname("2026-W50", 1))
    }

    private fun utc(y: Int, m: Int, d: Int): Long = java.time.LocalDate.of(y, m, d).atStartOfDay(java.time.ZoneOffset.UTC).toInstant().toEpochMilli()

    private class Fixture(now: Long, val onion: FriendEndpoint?, val reply: (String, JSONObject) -> JSONObject) {
        val calls = ArrayList<String>()
        var clock = 0L
        val wall = now
        val transport = DirectTransport(
            directory = File("unused"),
            enabled = { true },
            friends = { if (onion == null) emptyMap() else mapOf("friend-1" to onion) },
            generation = { 0 },
            announce = { _, _ -> },
            receive = { true },
            log = {},
            encode = { java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(it) },
            native = { op, args -> calls.add(op); reply(op, args) },
            wall = { wall },
            elapsed = { clock },
        )
    }

    private val envelope = ByteArray(100) { 7 }
    private fun fresh(now: Long) = FriendEndpoint("https://push.example/up1", "a".repeat(56) + ".onion", isoWeek(now))

    @Test fun anEnvelopeGoesDirectlyOnlyToAFriendWhoseAddressIsFromThisWeek() {
        val now = utc(2026, 12, 6) + day / 2
        val taken = Fixture(now, fresh(now)) { _, _ -> JSONObject().put("taken", true) }
        assertTrue(taken.transport.send(envelope, friend))
        assertEquals(listOf("internet_direct_send"), taken.calls)

        val stale = Fixture(now, fresh(now - 8 * day)) { _, _ -> JSONObject().put("taken", true) }
        assertFalse(stale.transport.send(envelope, friend))
        assertTrue("no connection is tried for an old address", stale.calls.isEmpty())

        val unknown = Fixture(now, null) { _, _ -> JSONObject().put("taken", true) }
        assertFalse(unknown.transport.send(envelope, friend))
        assertFalse(unknown.transport.send(envelope, ""))
        assertTrue(unknown.calls.isEmpty())
    }

    @Test fun aFailedHandOverIsNotTriedAgainForTenMinutes() {
        val now = utc(2026, 12, 6)
        val f = Fixture(now, fresh(now)) { _, _ -> JSONObject().put("taken", false) }
        assertFalse(f.transport.send(envelope, friend))
        assertFalse(f.transport.send(envelope, friend))
        assertEquals("only the first attempt connects", 1, f.calls.size)
        f.clock = 601_000
        assertFalse(f.transport.send(envelope, friend))
        assertEquals(2, f.calls.size)
    }

    @Test fun aWakeUpIsSentAtMostOnceEvery30SecondsPerFriend() {
        val now = utc(2026, 12, 6)
        val sent = CountDownLatch(2)
        val f = Fixture(now, fresh(now)) { _, _ -> sent.countDown(); JSONObject().put("status", 200) }
        f.transport.wake(friend)
        f.transport.wake(friend)
        f.clock = 10_000
        f.transport.wake(friend)
        f.clock = 31_000
        f.transport.wake(friend)
        assertTrue(sent.await(5, TimeUnit.SECONDS))
        Thread.sleep(200)
        assertEquals(listOf("internet_push", "internet_push"), f.calls.toList())
        f.transport.close()
    }

    @Test fun noWakeUpGoesToAFriendWithoutAnAddress() {
        val now = utc(2026, 12, 6)
        val f = Fixture(now, FriendEndpoint(null, null, null)) { _, _ -> JSONObject() }
        f.transport.wake(friend)
        Thread.sleep(100)
        assertTrue(f.calls.isEmpty())
        f.transport.close()
    }
}
