package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class InternetActivityTest {
    @Test fun agesReadPlainly() {
        assertEquals("just now", agoLabel(2_000))
        assertEquals("12 s ago", agoLabel(12_000))
        assertEquals("5 min ago", agoLabel(300_000))
        assertEquals("2 h ago", agoLabel(7_300_000))
    }

    @Test fun postAndCheckLines() {
        assertEquals("Stored by 2 of 3 relays · 12 s ago", postLine(PostRecord(2, 3, 1_000), 13_000))
        assertEquals("Stored by 1 of 3 relays · just now", postLine(PostRecord(1, 0, 1_000), 1_000))
        assertEquals("1 relay answered · 40 s ago", collectLine(CollectRecord(1, 0), 40_000))
        assertEquals("3 relays answered · 40 s ago", collectLine(CollectRecord(3, 0), 40_000))
    }

    @Test fun directLines() {
        assertEquals("Off", directLine(DirectPhase.Off, emptyList()))
        assertEquals("Ready", directLine(DirectPhase.Ready, emptyList()))
        assertNull(directLine(DirectPhase.Failed, emptyList()))
        val now = listOf("Ravi" to DirectReach("a", true, null), "Maya" to DirectReach("b", false, 3))
        assertEquals("Connected to Ravi now", directLine(DirectPhase.Ready, now))
        val ago = listOf("Maya" to DirectReach("b", false, 25), "Ravi" to DirectReach("a", false, 40))
        assertEquals("Last direct message 25 min ago", directLine(DirectPhase.Ready, ago))
    }

    @Test fun directStrengthFadesOverTheHour() {
        assertEquals(1f, directStrength(true, null), 0f)
        assertEquals(0f, directStrength(false, 60), 0f)
        assertEquals(0f, directStrength(false, null), 0f)
        assertTrue(directStrength(false, 5) > directStrength(false, 30))
        assertTrue(directStrength(false, 59) > 0f)
    }
}
