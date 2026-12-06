package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The "how it travelled" line says only what the endpoint recorded. */
class TravelLineTest {
    @Test fun nothingIsShownWhenTheRouteIsNotKnown() {
        assertNull(travelLine(false, emptyList()))
        assertNull(travelLine(true, emptyList()))
        assertNull(travelLine(false, listOf("carrier pigeon")))
    }

    @Test fun aReceivedMessageSaysHowItCame() {
        assertEquals("Came nearby", travelLine(false, listOf("nearby")))
        assertEquals("Came over the internet (through Tor)", travelLine(false, listOf("internet")))
    }

    @Test fun aSentMessageNamesEveryTransportThatConfirmedIt() {
        assertEquals("Sent nearby", travelLine(true, listOf("nearby")))
        assertEquals("Sent over the internet", travelLine(true, listOf("internet")))
        assertEquals("Sent nearby and over the internet", travelLine(true, listOf("internet", "nearby")))
    }
}
