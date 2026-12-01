package org.yapmessenger.app

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class SentAckTest {
    private fun offer(id: Byte, vararg keys: Byte): ByteArray {
        val out = ArrayList<Byte>()
        repeat(8) { out.add(id) }
        out.add(keys.size.toByte())
        for (k in keys) { repeat(48) { out.add(k) }; out.add(1); out.add(0) }
        return out.toByteArray()
    }
    private fun ack(id: Byte, index: Int) = ByteArray(8) { id } + byteArrayOf(index.toByte())

    @Test fun anAckSettlesTheKeyOfItsEntry() {
        val sent = offerKeys(offer(7, 10, 11, 12))
        assertNotNull(sent)
        assertArrayEquals(ByteArray(48) { 11 }, acknowledgedKey(sent, ack(7, 1)))
        assertArrayEquals(ByteArray(48) { 12 }, acknowledgedKey(sent, ack(7, 2)))
    }

    @Test fun anAckForAnotherOfferOrAnUnknownEntryMatchesNothing() {
        val sent = offerKeys(offer(7, 10, 11))
        assertNull(acknowledgedKey(sent, ack(8, 0)))
        assertNull(acknowledgedKey(sent, ack(7, 2)))
        assertNull(acknowledgedKey(sent, ByteArray(5)))
        assertNull(acknowledgedKey(null, ack(7, 0)))
    }

    @Test fun aMalformedOfferIsNotRemembered() {
        assertNull(offerKeys(ByteArray(4)))
        assertNull(offerKeys(offer(7, 10).copyOf(20)))
        assertNull(offerKeys(ByteArray(9)))
    }
}
