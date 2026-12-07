package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RelayHealthTest {
    private fun health(
        refused: Long = 0, timeouts: Long = 0, connectFailed: Long = 0, ok: Long = 0,
        reason: String = "", until: Long = 0
    ) = RelayHealth("relay.example", ok, refused, timeouts, connectFailed, reason, until)

    @Test
    fun aRelayWithNothingToSayHasNoLine() {
        assertNull(relayHealthLine(health(ok = 5), 1_000))
        assertNull(relayHealthLine(health(ok = 5, timeouts = 1, reason = "timeout: no answer in time"), 1_000))
    }

    @Test
    fun refusalsNameTheKindAndCount() {
        assertEquals("Refused 3 · rate-limited", relayHealthLine(health(refused = 3, ok = 2, reason = "rate-limited: slow down"), 1_000))
        assertEquals("Refused 1 · blocked", relayHealthLine(health(refused = 1, reason = "blocked: restricted"), 1_000))
    }

    @Test
    fun aBackedOffRelayShowsWhenItIsTriedAgain() {
        val now = 1_000_000L
        assertEquals("Not answering · trying again in 4 min", relayHealthLine(health(timeouts = 3, reason = "timeout: no answer", until = now + 4 * 60_000 - 5_000), now))
        assertEquals("Refused 3 · rate-limited · trying again in 5 min", relayHealthLine(health(refused = 3, reason = "rate-limited: x", until = now + 5 * 60_000), now))
        assertEquals("Not answering · trying again in 1 h", relayHealthLine(health(connectFailed = 9, reason = "connect-failed: x", until = now + 60 * 60_000), now))
        // Once the wait is over the backed-off wording goes.
        assertEquals("Not answering", relayHealthLine(health(timeouts = 3, reason = "timeout: x", until = now - 1), now))
    }

    @Test
    fun healthIsParsedFromNative() {
        val json = JSONArray().put(JSONObject().put("host", "relay.damus.io").put("ok", 4).put("refused", 2).put("timeouts", 1).put("connect_failed", 0).put("last_reason", "blocked: restricted").put("unhealthy_until_ms", 99))
        val parsed = parseRelayHealth(json).single()
        assertEquals(RelayHealth("relay.damus.io", 4, 2, 1, 0, "blocked: restricted", 99), parsed)
        assertEquals("blocked", refusalKind(parsed.lastReason))
        assertNull(refusalKind("timeout: no answer"))
        assertTrue(parseRelayHealth(null).isEmpty())
    }

    @Test
    fun onionProbeResultsReadPlainly() {
        assertEquals("relay.nostr.net onion route works (ws)", onionProbeLine("relay.nostr.net", "ws"))
        assertEquals("relay.nostr.net onion route not reachable", onionProbeLine("relay.nostr.net", ""))
    }

    @Test
    fun aRefusalIsLoggedOncePerRelayAndKindInTenMinutes() {
        val log = RefusalLog()
        assertTrue(log.shouldLog("relay.damus.io", "rate-limited", 0))
        assertFalse(log.shouldLog("relay.damus.io", "rate-limited", 599_999))
        assertTrue(log.shouldLog("relay.damus.io", "blocked", 1_000))
        assertTrue(log.shouldLog("nos.lol", "rate-limited", 1_000))
        assertTrue(log.shouldLog("relay.damus.io", "rate-limited", 600_000))
    }
}
