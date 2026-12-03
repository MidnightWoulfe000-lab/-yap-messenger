package org.yapmessenger.app

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class VoiceLevelsTest {
    @Test fun nothingToReadGivesNoBars() {
        assertNull(levels(emptyList(), 36))
    }

    @Test fun barsAreScaledToTheLoudestPart() {
        val bars = levels(listOf(0f, 0.25f, 1f, 1f), 4)!!
        assertEquals(4, bars.size)
        assertEquals(0f, bars[0], 0.001f)
        assertEquals(0.5f, bars[1], 0.001f) // square root of a quarter
        assertEquals(1f, bars[2], 0.001f)
    }

    @Test fun silenceGivesFlatBarsNotAnError() {
        assertArrayEquals(FloatArray(3), levels(listOf(0f, 0f, 0f), 3), 0f)
    }

    @Test fun fewerWindowsThanBarsStillFillsEveryBar() {
        val bars = levels(listOf(0.5f, 1f), 6)!!
        assertEquals(6, bars.size)
        assert(bars.all { it > 0f })
    }
}
