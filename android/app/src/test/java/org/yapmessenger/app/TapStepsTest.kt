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

    @Test fun groupJoinIsOneHoldOnBothPhones() {
        // One hold (owner decision, 4 December 2026): each side has a single step that mirrors the other.
        assertEquals("Hold your phone against the back of the newcomer's phone.", inviteStepText().title)
        assertEquals("Hold your phone against the back of the inviter's phone.", joinStepText().title)
        assertEquals(1 to 1, inviteStepText().number to inviteStepText().of)
        assertEquals(1 to 1, joinStepText().number to joinStepText().of)
    }

    @Test fun aMissingNameIsSomeone() {
        assertEquals("Someone", tapName(null))
        assertEquals("Someone", tapName("  "))
        assertEquals("Ravi", tapName(" Ravi "))
    }
}
