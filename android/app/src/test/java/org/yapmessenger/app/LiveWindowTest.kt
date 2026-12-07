package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LiveWindowTest {
    private val minute = 60_000L

    @Test fun staysClosedUntilSomethingHappens() {
        val w = LiveWindow()
        assertEquals(LiveChange.None, w.update(1_000, foreground = false))
        assertFalse(w.isOpen)
    }

    @Test fun aWakeUpOpensItAndItClosesTwoMinutesLater() {
        val w = LiveWindow()
        w.noteWake(10_000)
        assertEquals(LiveChange.Opened, w.update(10_000, false))
        assertEquals(LiveChange.None, w.update(10_000 + 2 * minute - 1, false))
        assertTrue(w.isOpen)
        assertEquals(LiveChange.Closed, w.update(10_000 + 2 * minute, false))
        assertFalse(w.isOpen)
    }

    @Test fun aWakeUpInAnOpenWindowOnlyExtendsIt() {
        val w = LiveWindow()
        w.noteWake(0)
        assertEquals(LiveChange.Opened, w.update(0, false))
        w.noteWake(90_000)
        // Not a new opening: the caller starts no new round.
        assertEquals(LiveChange.None, w.update(90_000, false))
        assertEquals(LiveChange.None, w.update(200_000, false))
        assertEquals(LiveChange.Closed, w.update(90_000 + 2 * minute, false))
    }

    @Test fun theForegroundHoldsItOpenAndGoingToTheBackgroundStartsTheTwoMinutes() {
        val w = LiveWindow()
        assertEquals(LiveChange.Opened, w.update(0, true))
        assertEquals(LiveChange.None, w.update(10 * minute, true))
        // Went to the background at 10 minutes and 3 seconds.
        assertEquals(LiveChange.None, w.update(10 * minute + 3_000, false))
        assertEquals(LiveChange.None, w.update(12 * minute, false))
        assertEquals(LiveChange.Closed, w.update(12 * minute + 3_000, false))
    }

    @Test fun aSendOrAnEnvelopeExtendsIt() {
        val w = LiveWindow()
        w.noteSend(0)
        assertEquals(LiveChange.Opened, w.update(0, false))
        w.noteEnvelope(100_000)
        assertEquals(LiveChange.None, w.update(200_000, false))
        w.noteSend(210_000)
        assertEquals(LiveChange.None, w.update(300_000, false))
        assertEquals(LiveChange.Closed, w.update(210_000 + 2 * minute, false))
        // A later send opens it again.
        w.noteSend(1_000_000)
        assertEquals(LiveChange.Opened, w.update(1_000_000, false))
    }

    @Test fun aCallerThatMayNotOpenOnlyKeepsOrClosesIt() {
        val w = LiveWindow()
        w.noteWake(0)
        assertEquals(LiveChange.None, w.update(0, false, allowOpen = false))
        assertFalse(w.isOpen)
        assertEquals(LiveChange.Opened, w.update(1, false))
        // Going to the background is noticed by a caller that cannot open, and the window then runs two minutes.
        assertEquals(LiveChange.None, w.update(5 * minute, true, allowOpen = false))
        assertEquals(LiveChange.None, w.update(5 * minute + 1_000, false, allowOpen = false))
        assertEquals(LiveChange.Closed, w.update(5 * minute + 1_000 + 2 * minute, false, allowOpen = false))
    }

    @Test fun closingByHandForgetsEarlierActivity() {
        val w = LiveWindow()
        w.noteWake(0)
        w.update(0, false)
        assertTrue(w.close())
        assertFalse(w.close())
        assertEquals(LiveChange.None, w.update(1_000, false))
    }
}
