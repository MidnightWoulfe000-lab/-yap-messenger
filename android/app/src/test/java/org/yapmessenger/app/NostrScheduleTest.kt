package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class NostrScheduleTest {
    private val hour = 3_600_000L
    private fun window(now: Long) = (now / hour - 25..now / hour + 1).map { WantedLabel("label-$it", it) }

    @Test fun firstRoundAsksEveryLabelStartingFromItsOwnHour() {
        val now = 1_000_000 * hour + 20 * 60_000
        val asks = chooseAsks(window(now), now, emptyMap(), limit = 100)
        assertEquals(27, asks.size)
        val current = asks.first()
        assertEquals("label-${now / hour}", current.label)
        assertEquals((now / hour) * 3600 - 300, current.since)
    }

    @Test fun afterwardsOnlyThisHoursLabelIsAsked() {
        val now = 1_000_000 * hour + 20 * 60_000
        val last = window(now).associate { it.label to now / 1000 - 30 }
        val asks = chooseAsks(window(now), now, last)
        assertEquals(listOf("label-${now / hour}"), asks.map { it.label })
        assertEquals(now / 1000 - 30 - 120, asks.single().since)
    }

    @Test fun theNextHourIsAskedOnlyNearTheEndAndThePreviousOnlyJustAfterTheStart() {
        val last = { now: Long -> window(now).associate { it.label to now / 1000 - 30 } }
        val late = 1_000_000 * hour + 55 * 60_000
        assertEquals(listOf("label-${late / hour + 1}", "label-${late / hour}"), chooseAsks(window(late), late, last(late)).map { it.label })
        val early = 1_000_001 * hour + 5 * 60_000
        assertEquals(listOf("label-${early / hour}", "label-${early / hour - 1}"), chooseAsks(window(early), early, last(early)).map { it.label })
    }

    @Test fun anOldLabelIsAskedAgainAfterTwoHours() {
        val now = 1_000_000 * hour + 20 * 60_000
        val old = WantedLabel("old", now / hour - 10)
        val fresh = chooseAsks(listOf(old), now, mapOf("old" to now / 1000 - 3600))
        assertTrue(fresh.isEmpty())
        val stale = chooseAsks(listOf(old), now, mapOf("old" to now / 1000 - 7300))
        assertEquals(listOf("old"), stale.map { it.label })
        assertEquals(now / 1000 - 7300 - 120, stale.single().since)
    }

    @Test fun theRoundIsCapped() {
        val now = 1_000_000 * hour
        val many = (0 until 200).map { WantedLabel("l$it", now / hour - it % 20) }
        assertEquals(48, chooseAsks(many, now, emptyMap()).size)
    }
}
