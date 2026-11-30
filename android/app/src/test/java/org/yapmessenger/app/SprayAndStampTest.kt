package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class SprayAndStampTest {
    private val key = ByteArray(48) { it.toByte() }

    @Test fun stampVerifiesAndIsBoundToTheEnvelope() {
        val stamp = EffortStamp.make(key, bits = 12)
        assertTrue(EffortStamp.valid(key, stamp, bits = 12))
        val other = key.clone().also { it[0] = 99 }
        // A stamp for one envelope almost never fits another (1 in 4096 at 12 bits).
        assertFalse(EffortStamp.valid(other, stamp, bits = 12) && EffortStamp.valid(other, stamp, bits = 16))
        assertFalse(EffortStamp.valid(key, ByteArray(7), bits = 12))
    }

    @Test fun realDifficultyStampIsValid() {
        val stamp = EffortStamp.make(key)
        assertTrue(EffortStamp.valid(key, stamp))
    }

    @Test fun randomStampsAreRejected() {
        var accepted = 0
        repeat(2000) { if (EffortStamp.valid(key, ByteArray(8) { _ -> (it * 31 + 7).toByte() })) accepted++ }
        assertTrue(accepted < 3)
    }
}
