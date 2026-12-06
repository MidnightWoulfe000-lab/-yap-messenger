package org.yapmessenger.app

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PairingNearbyTest {
    private fun started(): PairingNearby = PairingNearby().also { assertTrue(it.begin(0, savedOn = false)) }

    @Test fun stays_on_while_pairing_runs_on_screen() {
        val p = started()
        assertFalse(p.shouldStop(10_000, screenOpen = true, inProgress = true))
        assertFalse(p.shouldStop(100_000, screenOpen = true, inProgress = true))
    }

    @Test fun finished_stops_after_the_grace_not_before() {
        val p = started()
        p.finished(20_000)
        assertFalse(p.shouldStop(24_000, screenOpen = true, inProgress = false))
        assertTrue(p.shouldStop(25_000, screenOpen = true, inProgress = false))
    }

    @Test fun failed_stops_at_once() {
        val p = started()
        p.failed(31_000)
        assertTrue(p.shouldStop(31_000, screenOpen = true, inProgress = false))
    }

    @Test fun failure_cuts_a_pending_grace_short() {
        val p = started()
        p.finished(10_000); p.failed(11_000)
        assertTrue(p.shouldStop(11_000, screenOpen = true, inProgress = false))
    }

    @Test fun leaving_the_screens_stops_when_nothing_is_in_progress() {
        val p = started()
        assertFalse(p.shouldStop(5_000, screenOpen = false, inProgress = false))
        assertTrue(p.shouldStop(7_000, screenOpen = false, inProgress = false))
    }

    @Test fun a_quick_move_between_pairing_screens_does_not_stop_it() {
        val p = started()
        assertFalse(p.shouldStop(5_000, screenOpen = false, inProgress = false))
        assertFalse(p.shouldStop(5_200, screenOpen = true, inProgress = false))
        assertFalse(p.shouldStop(6_900, screenOpen = true, inProgress = false))
    }

    @Test fun leaving_the_screens_keeps_it_on_while_a_pairing_is_in_progress() {
        val p = started()
        assertFalse(p.shouldStop(50_000, screenOpen = false, inProgress = true))
        assertFalse(p.shouldStop(120_000, screenOpen = false, inProgress = true))
    }

    @Test fun three_minute_limit_stops_even_when_still_in_progress() {
        val p = started()
        assertFalse(p.shouldStop(179_999, screenOpen = true, inProgress = true))
        assertTrue(p.shouldStop(180_000, screenOpen = true, inProgress = true))
    }

    @Test fun turning_it_on_by_hand_means_it_is_never_switched_off() {
        val p = started()
        assertTrue(p.userTurnedOn())
        assertFalse(p.active)
        assertFalse(p.shouldStop(500_000, screenOpen = false, inProgress = false))
        assertFalse(p.end())
    }

    @Test fun already_on_before_the_pairing_is_never_switched_off() {
        val p = PairingNearby()
        assertFalse(p.begin(0, savedOn = true))
        assertFalse(p.active)
        p.finished(1_000)
        assertFalse(p.shouldStop(600_000, screenOpen = false, inProgress = false))
    }

    @Test fun a_second_scan_keeps_the_radio_and_restarts_the_timers() {
        val p = started()
        p.finished(10_000)
        assertFalse(p.begin(12_000, savedOn = false))
        assertFalse(p.shouldStop(16_000, screenOpen = true, inProgress = true))
        assertFalse(p.shouldStop(191_999, screenOpen = true, inProgress = true))
        assertTrue(p.shouldStop(192_000, screenOpen = true, inProgress = true))
    }

    @Test fun end_reports_once() {
        val p = started()
        assertTrue(p.end())
        assertFalse(p.end())
    }
}
