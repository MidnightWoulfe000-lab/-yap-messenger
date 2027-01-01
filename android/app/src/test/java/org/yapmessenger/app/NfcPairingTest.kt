package org.yapmessenger.app

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NfcPairingTest {
    private fun select(aid: ByteArray = NfcPairing.AID) = byteArrayOf(0x00, 0xA4.toByte(), 0x04, 0x00, aid.size.toByte()) + aid + byteArrayOf(0x00)
    private fun read(offset: Int, le: Int) = byteArrayOf(0x80.toByte(), 0xB0.toByte(), (offset shr 8).toByte(), offset.toByte(), le.toByte())

    @Test fun selectingOurAidIsAccepted() {
        val card = PairingApdu { "hello".toByteArray() }
        assertArrayEquals(PairingApdu.SW_OK, card.respond(select()))
    }

    @Test fun selectingAnotherAidIsRefused() {
        val card = PairingApdu { "hello".toByteArray() }
        assertArrayEquals(PairingApdu.SW_NOT_FOUND, card.respond(select(byteArrayOf(0xF0.toByte(), 1, 2, 3, 4))))
        // And nothing can be read afterwards.
        assertArrayEquals(PairingApdu.SW_NOT_ALLOWED, card.respond(read(0, 16)))
    }

    @Test fun nothingIsServedWhenNoCodeIsShowing() {
        val card = PairingApdu { null }
        assertArrayEquals(PairingApdu.SW_NOT_FOUND, card.respond(select()))
        assertArrayEquals(PairingApdu.SW_NOT_ALLOWED, card.respond(read(0, 16)))
    }

    @Test fun readingBeforeSelectingIsRefused() {
        val card = PairingApdu { "hello".toByteArray() }
        assertArrayEquals(PairingApdu.SW_NOT_ALLOWED, card.respond(read(0, 16)))
    }

    @Test fun readReturnsTheSliceThenNinetyThousand() {
        val card = PairingApdu { "hello world".toByteArray() }
        card.respond(select())
        assertArrayEquals("llo w".toByteArray() + PairingApdu.SW_OK, card.respond(read(2, 5)))
        assertArrayEquals(PairingApdu.SW_OK, card.respond(read(11, 5)))
        assertArrayEquals(PairingApdu.SW_BAD_OFFSET, card.respond(read(12, 5)))
    }

    @Test fun anythingElseIsRefused() {
        val card = PairingApdu { "hello".toByteArray() }
        card.respond(select())
        assertArrayEquals(PairingApdu.SW_BAD_INS, card.respond(byteArrayOf(0x00, 0xB0.toByte(), 0, 0, 5)))
        assertArrayEquals(PairingApdu.SW_BAD_INS, card.respond(byteArrayOf(0x80.toByte(), 0xD6.toByte(), 0, 0, 1, 7)))
        assertArrayEquals(PairingApdu.SW_BAD_CLASS, card.respond(byteArrayOf(0x90.toByte(), 0xB0.toByte(), 0, 0, 5)))
        assertArrayEquals(PairingApdu.SW_WRONG_LENGTH, card.respond(byteArrayOf(0x00, 0xA4.toByte())))
        assertArrayEquals(PairingApdu.SW_WRONG_LENGTH, card.respond(ByteArray(0)))
    }

    @Test fun deactivationForgetsTheSelection() {
        val card = PairingApdu { "hello".toByteArray() }
        card.respond(select())
        card.reset()
        assertArrayEquals(PairingApdu.SW_NOT_ALLOWED, card.respond(read(0, 5)))
    }

    @Test fun theReaderGetsBackTheSameTextInSlices() {
        val text = "yap-pair-" + "0123456789abcdef".repeat(60)   // longer than several slices
        val card = PairingApdu { text.toByteArray() }
        assertEquals(NfcRead.Got(text), readPairingResult { card.respond(it) })
    }

    @Test fun aPayloadThatIsExactlyOneSliceStillEnds() {
        val text = "x".repeat(PairingApdu.MAX_SLICE)
        val card = PairingApdu { text.toByteArray() }
        assertEquals(NfcRead.Got(text), readPairingResult { card.respond(it) })
    }

    @Test fun theReaderGivesUpOnAnotherCard() {
        assertEquals(NfcRead.WrongPhone, readPairingResult { PairingApdu.SW_NOT_FOUND })
    }

    @Test fun theAidIsInTheProprietaryRange() {
        assertEquals(0xF0, NfcPairing.AID[0].toInt() and 0xFF)
        assertEquals(NfcPairing.AID_HEX, NfcPairing.AID.joinToString("") { "%02X".format(it) })
    }
}
