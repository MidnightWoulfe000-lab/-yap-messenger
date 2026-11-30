package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** The host reads the engine's group list as it is: members, open removal votes, join requests. */
class GroupViewTest {
    private fun group(extra: JSONObject.() -> Unit = {}) = JSONObject()
        .put("id", "g1").put("members", 3).put("member", true).put("keys", JSONArray(listOf("aa", "bb", "cc")))
        .put("me", "aa").put("collective", false).apply(extra)

    @Test fun aGroupWithNoOpenVotesOrRequestsHasNone() {
        val g = parseGroups(JSONArray().put(group())).single()
        assertEquals(3, g.members); assertTrue(g.member); assertEquals("aa", g.me)
        assertTrue(g.removals.isEmpty() && g.requests.isEmpty())
    }

    @Test fun openRemovalVotesAndJoinRequestsAreReadWithTheirCounts() {
        val g = parseGroups(JSONArray().put(group {
            put("window_ms", 60_000)
            put("removals", JSONArray().put(JSONObject().put("proposal", "p1").put("target", "cc").put("supporters", 1).put("threshold", 2).put("voted", false)))
            put("requests", JSONArray().put(JSONObject().put("proposal", "p2").put("candidate", "dd").put("sponsor", "aa")
                .put("approvals", 1).put("approved_by_me", false).put("mine", true)))
        })).single()
        assertEquals(60_000L, g.windowMs)
        assertEquals(GroupRemoval("p1", "cc", 1, 2, false), g.removals.single())
        assertEquals(GroupRequest("p2", "dd", "aa", 1, false, true), g.requests.single())
    }

    @Test fun noListIsNoGroups() {
        assertTrue(parseGroups(null).isEmpty())
    }

    @Test fun aMemberIsShownByAShortKeyAndYouByName() {
        assertEquals("You", memberLabel("aa", "aa"))
        assertEquals("Member 0123abcd", memberLabel("0123abcdef", "aa"))
    }
}
