package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class TapStepsTest {
    @Test fun aGoodReadIsGotAndTheTextIsExact() {
        val card = PairingApdu { "yap:v2:abc".toByteArray() }
        assertEquals(NfcRead.Got("yap:v2:abc"), readPairingResult { card.respond(it) })
    }

    @Test fun anotherCardIsTheWrongPhone() {
        assertEquals(NfcRead.WrongPhone, readPairingResult { PairingApdu.SW_NOT_FOUND })
    }

    @Test fun losingTheTagPartWayIsPulledApart() {
        val card = PairingApdu { "x".repeat(600).toByteArray() }
        var calls = 0
        val result = readPairingResult { if (++calls == 3) throw IOException("Tag was lost.") else card.respond(it) }
        assertEquals(NfcRead.PulledApart, result)
    }

    @Test fun losingTheTagAtOnceIsPulledApartToo() {
        assertEquals(NfcRead.PulledApart, readPairingResult { throw IOException("Tag was lost.") })
    }

    @Test fun onlyBadTapsAreProblems() {
        assertNull(tapProblemOf(NfcRead.Got("x")))
        assertEquals(TapProblem.WrongPhone, tapProblemOf(NfcRead.WrongPhone))
        assertEquals(TapProblem.PulledApart, tapProblemOf(NfcRead.PulledApart))
    }

    @Test fun thePhonesOwnNfcStateComesFirst() {
        assertEquals(TapProblem.NoNfc, currentTapProblem(NfcState.None, TapProblem.PulledApart, true))
        assertEquals(TapProblem.NfcOff, currentTapProblem(NfcState.Off, TapProblem.PulledApart, true))
        assertEquals(TapProblem.PulledApart, currentTapProblem(NfcState.On, TapProblem.PulledApart, true))
        assertEquals(TapProblem.TimedOut, currentTapProblem(NfcState.On, null, true))
        assertNull(currentTapProblem(NfcState.On, null, false))
    }

    @Test fun everyProblemSaysWhatAndHowToFixIt() {
        TapProblem.entries.forEach { assertTrue(it.what.isNotBlank() && it.fix.isNotBlank()) }
        assertEquals("Hold them together a little longer.", TapProblem.PulledApart.fix)
        assertEquals("Use the QR code instead.", TapProblem.NoNfc.fix)
    }

    @Test fun adminStepsKeepTheReviewedOrder() {
        assertEquals("Hold the newcomer's phone against the back of yours.", adminStepText(AdminPhase.First, "Ravi").title)
        assertEquals(1, adminStepText(AdminPhase.First, "Ravi").number)
        // The newcomer's code is read first, and only after the admin says yes does step 2 begin.
        assertEquals(1, adminStepText(AdminPhase.Confirm, "Ravi").number)
        val second = adminStepText(AdminPhase.Second, "Ravi")
        assertEquals(2, second.number)
        assertEquals("Hold your phone against the back of Ravi's phone.", second.title)
        assertTrue(second.still.contains("Ravi's phone is reading"))
    }

    @Test fun newcomerStepsAreTheMirror() {
        val first = newcomerStepText(NewcomerPhase.First)
        val second = newcomerStepText(NewcomerPhase.Second)
        assertEquals("Hold your phone against the back of the inviter's phone.", first.title)
        assertEquals(1 to 2, first.number to first.of)
        assertEquals("Now hold the inviter's phone against the back of yours.", second.title)
        assertEquals(2 to 2, second.number to second.of)
    }

    @Test fun aMissingNameIsSomeone() {
        assertEquals("Someone", tapName(null))
        assertEquals("Someone", tapName("  "))
        assertEquals("Ravi", tapName(" Ravi "))
    }
}
