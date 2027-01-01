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
}
