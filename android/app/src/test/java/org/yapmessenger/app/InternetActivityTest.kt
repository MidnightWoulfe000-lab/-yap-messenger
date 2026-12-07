package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class InternetActivityTest {
    @Test fun agesReadPlainly() {
        assertEquals("just now", agoLabel(2_000))
        assertEquals("12 s ago", agoLabel(12_000))
        assertEquals("5 min ago", agoLabel(300_000))
        assertEquals("2 h ago", agoLabel(7_300_000))
    }

    @Test fun postAndCheckLines() {
        assertEquals("Stored by 2 of 3 relays · 12 s ago", postLine(PostRecord(2, 3, 1_000), 13_000))
        assertEquals("Stored by 1 of 3 relays · just now", postLine(PostRecord(1, 0, 1_000), 1_000))
        assertEquals("1 relay answered · 40 s ago", collectLine(CollectRecord(1, 0), 40_000))
        assertEquals("3 relays answered · 40 s ago", collectLine(CollectRecord(3, 0), 40_000))
    }

    @Test fun directLines() {
        assertEquals("Off", directLine(DirectPhase.Off, emptyList()))
        assertEquals("Ready", directLine(DirectPhase.Ready, emptyList()))
        assertNull(directLine(DirectPhase.Failed, emptyList()))
        val now = listOf("Ravi" to DirectReach("a", true, null), "Maya" to DirectReach("b", false, 3))
        assertEquals("Connected to Ravi now", directLine(DirectPhase.Ready, now))
        val ago = listOf("Maya" to DirectReach("b", false, 25), "Ravi" to DirectReach("a", false, 40))
        assertEquals("Last direct message 25 min ago", directLine(DirectPhase.Ready, ago))
    }

    @Test fun directStrengthFadesOverTheHour() {
        assertEquals(1f, directStrength(true, null), 0f)
        assertEquals(0f, directStrength(false, 60), 0f)
        assertEquals(0f, directStrength(false, null), 0f)
        assertTrue(directStrength(false, 5) > directStrength(false, 30))
        assertTrue(directStrength(false, 59) > 0f)
    }

    @Test fun relayStrengthFadesOverFiveMinutes() {
        assertEquals(1f, relayStrength(1_000, 1_000), 0f)
        assertEquals(0f, relayStrength(0, RELAY_FADE_MS), 0f)
        assertEquals(0f, relayStrength(0, RELAY_FADE_MS * 2), 0f)
        assertEquals(0.5f, relayStrength(0, RELAY_FADE_MS / 2), 0.001f)
        assertEquals(1f, relayStrength(5_000, 1_000), 0f)
        assertTrue(relayStrength(0, 60_000) > relayStrength(0, 120_000))
    }

    @Test fun relayShortNameDropsPrefixAndTldOnlyWhenReadable() {
        assertEquals("damus", relayShortName("relay.damus.io"))
        assertEquals("snort", relayShortName("relay.snort.social"))
        assertEquals("nostr.mom", relayShortName("nostr.mom"))
        assertEquals("nos.lol", relayShortName("nos.lol"))
        assertEquals("nostr-pub.wellorder", relayShortName("nostr-pub.wellorder.net"))
        assertEquals("127.0.0.1", relayShortName("127.0.0.1"))
        assertEquals("damus", relayShortName("Relay.Damus.IO"))
        assertEquals("", relayShortName(""))
    }

    @Test fun relayCountLabelPluralises() {
        assertEquals("1 relay", relayCountLabel(1))
        assertEquals("3 relays", relayCountLabel(3))
    }

    @Test fun recentRelayLinesAreNewestFirstCappedAndWithinTheHour() {
        val now = 10_000_000L
        val times = mapOf(
            "relay.damus.io" to now - 8_000,
            "nos.lol" to now - 120_000,
            "old.example.com" to now - RELAY_LIST_MS - 1,
            "relay.snort.social" to now - 30_000
        )
        assertEquals(listOf("damus · 8 s ago", "snort · 30 s ago", "nos.lol · 2 min ago"), recentRelayLines(times, now))
        assertEquals(listOf("damus · 8 s ago"), recentRelayLines(times, now, max = 1))
        assertEquals(emptyList<String>(), recentRelayLines(emptyMap(), now))
    }

    @Test fun relaysSeenCountsDistinctHostsInTheLastHour() {
        val now = 10_000_000L
        val times = mapOf("a" to now, "b" to now - 30 * 60_000L, "c" to now - 61 * 60_000L, "d" to now + 5_000)
        // "d" answered after the screen's clock last ticked (it ticks every 5 s): it still counts.
        assertEquals(3, relaysSeenCount(times, now))
        assertEquals(1, recentRelayLines(mapOf("e" to now + 3_000), now).size)
        assertEquals(0, relaysSeenCount(emptyMap(), now))
    }

    @Test fun relaysLineIsSteady() {
        val now = 10_000_000L
        assertEquals("Connecting…", relaysLine(emptyMap(), now, TorState.Starting))
        assertEquals("Connecting…", relaysLine(emptyMap(), now, TorState.Ready))
        assertEquals("None heard yet", relaysLine(emptyMap(), now, TorState.Idle))
        val times = mapOf("a" to now - 4_000, "b" to now - 20_000)
        assertEquals("2 relays · last answer just now", relaysLine(times, now, TorState.Ready))
        assertEquals("2 relays · last answer 14 s ago", relaysLine(times, now + 10_000, TorState.Ready))
        assertEquals("1 relay · last answer 5 min ago", relaysLine(mapOf("a" to now - 300_000), now, TorState.Ready))
    }

    @Test fun mergeOnlyGrowsAndNeverBlanks() {
        val first = mergeRelayTimes(emptyMap(), listOf(" A.io ", "b.io", ""), 1_000)
        assertEquals(mapOf("a.io" to 1_000L, "b.io" to 1_000L), first)
        assertEquals(first, mergeRelayTimes(first, emptyList(), 2_000))
        val later = mergeRelayTimes(first, listOf("a.io"), 5_000)
        assertEquals(5_000L, later["a.io"])
        assertEquals(1_000L, later["b.io"])
        assertEquals(5_000L, mergeRelayTimes(later, listOf("a.io"), 3_000)["a.io"])
        val old = mergeRelayTimes(later, listOf("c.io"), 5_000 + RELAY_LIST_MS + 1)
        assertEquals(setOf("c.io"), old.keys)
    }
}
