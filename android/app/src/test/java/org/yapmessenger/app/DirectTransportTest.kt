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

    @Test fun theWeekIsAlwaysWrittenInPlainDigitsWhateverTheLanguage() {
        // The endpoint refuses a week that is not ASCII ("2026-W49"), so an address told in a
        // language with other digits would never reach a friend.
        val before = java.util.Locale.getDefault()
        try {
            for (locale in listOf(java.util.Locale("ar", "EG"), java.util.Locale("fa", "IR"), java.util.Locale("hi", "IN"))) {
                java.util.Locale.setDefault(locale)
                assertEquals("2026-W49", isoWeek(utc(2026, 12, 6)))
            }
        } finally { java.util.Locale.setDefault(before) }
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

    @Test fun aFailedHandOverIsNotTriedAgainForTwoMinutes() {
        val now = utc(2026, 12, 6)
        val f = Fixture(now, fresh(now)) { _, _ -> JSONObject().put("taken", false) }
        assertFalse(f.transport.send(envelope, friend))
        assertFalse(f.transport.send(envelope, friend))
        assertEquals("only the first attempt connects", 1, f.calls.size)
        f.clock = 119_000
        assertFalse(f.transport.send(envelope, friend))
        assertEquals("still skipped just before two minutes", 1, f.calls.size)
        f.clock = 121_000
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

    @Test fun warmUpOpensOneConnectionOnlyForFriendsWithAFreshAddress() {
        val now = utc(2026, 12, 6) + day / 2
        val warmed = CountDownLatch(2)
        val seen = java.util.concurrent.CopyOnWriteArrayList<String>()
        val transport = DirectTransport(
            directory = File("unused"), enabled = { true },
            friends = { mapOf("fresh" to fresh(now), "old" to fresh(now - 8 * day), "none" to FriendEndpoint("u", null, null), "fresh2" to fresh(now)) },
            generation = { 0 }, announce = { _, _ -> }, receive = { true }, log = {},
            native = { op, args -> seen.add(op + ":" + args.getString("address").take(1)); warmed.countDown(); JSONObject().put("warm", true) },
            wall = { now }, elapsed = { 0L },
        )
        transport.warmUp()
        assertTrue(warmed.await(5, TimeUnit.SECONDS))
        Thread.sleep(200)
        assertEquals(listOf("internet_direct_warm:a", "internet_direct_warm:a"), seen.toList())
        transport.warmUp()
        Thread.sleep(200)
        assertEquals("a second warm-up inside the hold time does nothing", 2, seen.size)
        assertEquals(setOf("fresh", "fresh2"), transport.presence.snapshot(1_000).filter { it.connectedNow }.map { it.contact }.toSet())
        transport.close()
    }

    @Test fun theOnionAddressIsAnnouncedOnlyOnceTheServiceIsPublished() {
        val now = utc(2026, 12, 6)
        val announced = java.util.concurrent.CopyOnWriteArrayList<String>()
        val waits = java.util.concurrent.atomic.AtomicInteger()
        val done = CountDownLatch(1)
        val transport = DirectTransport(
            directory = File("unused"), enabled = { true }, friends = { emptyMap() }, generation = { 0 },
            announce = { a, _ -> announced.add(a); done.countDown() }, receive = { true }, log = {},
            native = { op, _ -> when (op) {
                "internet_onion_start" -> JSONObject().put("address", "x".repeat(56) + ".onion")
                "internet_onion_wait" -> JSONObject().put("published", waits.incrementAndGet() >= 3).put("reason", "not yet")
                else -> JSONObject().put("envelopes", org.json.JSONArray())
            } },
            wall = { now }, elapsed = { 0L },
        )
        transport.maintain(true)
        assertTrue(done.await(5, TimeUnit.SECONDS))
        assertEquals("waited until the third answer", 3, waits.get())
        assertEquals(1, announced.size)
        for (i in 0 until 100) { if (transport.status.phase == DirectPhase.Ready) break; Thread.sleep(20) }
        assertEquals(DirectPhase.Ready, transport.status.phase)
        transport.forget()
        transport.close()
    }

    @Test fun anUnpublishedServiceIsNotAnnouncedAndTheStatusSaysWhy() {
        val now = utc(2026, 12, 6)
        var clock = 0L
        val failed = CountDownLatch(1)
        val announced = java.util.concurrent.atomic.AtomicInteger()
        val transport = DirectTransport(
            directory = File("unused"), enabled = { true }, friends = { emptyMap() }, generation = { 0 },
            announce = { _, _ -> announced.incrementAndGet() }, receive = { true }, log = {},
            native = { op, _ -> when (op) {
                "internet_onion_start" -> JSONObject().put("address", "x".repeat(56) + ".onion")
                "internet_onion_wait" -> { clock += 60_000; JSONObject().put("published", false).put("reason", "not published in time") }
                else -> JSONObject().put("envelopes", org.json.JSONArray())
            } },
            wall = { now }, elapsed = { clock }, changed = { failed.countDown() },
        )
        transport.maintain(true)
        Thread.sleep(500)
        assertEquals(0, announced.get())
        assertEquals(DirectPhase.Failed, transport.status.phase)
        assertEquals("Direct: couldn’t start (not published in time)", transport.status.line)
        transport.close()
    }

    @Test fun presenceIsConnectedNowThenMinutesAgoThenHiddenAfterAnHour() {
        val p = DirectPresence()
        p.connected("a", until = 20_000)
        p.reached("b", at = 0)
        p.reached("a", at = 5_000)
        val early = p.snapshot(10_000)
        assertEquals(listOf("a", "b"), early.map { it.contact })
        assertTrue(early[0].connectedNow)
        assertEquals("Connected now", early[0].label)
        assertEquals("Reached directly just now", early[1].label)
        val later = p.snapshot(25_000 + 5 * 60_000)
        assertEquals(listOf("a", "b"), later.map { it.contact })
        assertFalse(later[0].connectedNow)
        assertEquals("Reached directly 5 min ago", later[0].label)
        assertEquals(2, p.reachedLastHour(25_000 + 5 * 60_000))
        val gone = p.snapshot(3_600_000 + 5_000)
        assertTrue("hidden after an hour", gone.isEmpty())
        assertEquals(0, p.reachedLastHour(3_600_000 + 5_000))
    }

    @Test fun statusLinesArePlainWords() {
        assertEquals("Direct: off", DirectStatus(DirectPhase.Off).line)
        assertEquals("Direct: starting…", DirectStatus(DirectPhase.Starting).line)
        assertEquals("Direct: ready — friends can reach this phone", DirectStatus(DirectPhase.Ready).line)
    }
}
