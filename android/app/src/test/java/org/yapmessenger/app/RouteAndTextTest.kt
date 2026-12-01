package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The route shown for a message comes from the hop count the envelope reports, and only for a received one. */
class RouteAndTextTest {
    private fun received(hopsLeft: Int?) = ChatMessage(false, "hi", "", 1, 1, hopsLeft = hopsLeft)
    private fun sent() = ChatMessage(true, "hi", "", 1, 1, acknowledgedAt = 2)

    @Test fun theRouteIsTheStartingHopsMinusTheHopsLeft() {
        assertEquals(MessageRoute.Direct, routeFromHops(START_HOPS))
        assertEquals(MessageRoute.Relayed(1), routeFromHops(7))
        assertEquals(MessageRoute.Relayed(2), routeFromHops(6))
        assertEquals(MessageRoute.Relayed(8), routeFromHops(0))
        // A hop byte the envelope could not honestly have: never more than the starting hops, never negative.
        assertEquals(MessageRoute.Direct, routeFromHops(200))
    }

    @Test fun receivedMessagesSayHowManyPhonesPassedThemOnAndThatItIsOnlyReported() {
        assertEquals("Direct · as the envelope reports, not proven", messageRoute(received(8), false).describe(false))
        assertEquals("Passed on by 1 phone · as the envelope reports, not proven", messageRoute(received(7), false).describe(false))
        assertEquals("Passed on by 3 phones · as the envelope reports, not proven", messageRoute(received(5), false).describe(false))
    }

    @Test fun aSentMessageClaimsNoRoute() {
        assertEquals(MessageRoute.NotKnownWhenSent, messageRoute(sent(), false))
        assertEquals("Route not known for messages you send", messageRoute(sent(), false).describe(false))
        // Even with a hop count attached by mistake, a sent message does not claim one.
        assertEquals(MessageRoute.NotKnownWhenSent, messageRoute(sent().copy(hopsLeft = 3), false))
    }

    @Test fun anOldReceivedMessageWithNoHopCountSaysItWasNotRecorded() {
        assertEquals("Not recorded for this message", messageRoute(received(null), false).describe(false))
    }

    @Test fun noRouteTextNamesAPhone() {
        listOf(received(8), received(6), sent(), received(null)).forEach {
            val text = messageRoute(it, false).describe(false)
            assertEquals(false, text.contains("Pixel") || text.contains("Nothing"))
        }
    }

    @Test fun aNullFieldIsNotTheTextNull() {
        val result = JSONObject("{\"ack\":null,\"deliver\":\"\",\"frame\":\"AAEC\"}")
        assertNull(result.text("ack"))
        assertNull(result.text("deliver"))
        assertNull(result.text("missing"))
        assertEquals("AAEC", result.text("frame"))
    }
}
