package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** The host reads the engine's settings, roles and what this phone may change, exactly as given. */
class GroupToolkitViewTest {
    private fun settings(review: Boolean = false, minutes: Int = 5) = JSONObject().put("independent_approval", true)
        .put("group_revoking", true).put("group_scramble", false).put("rejection_review", review).put("minutes", minutes)

    private fun group(extra: JSONObject.() -> Unit = {}) = JSONObject()
        .put("id", "g1").put("members", 3).put("member", true).put("me", "aa").put("collective", false)
        .put("settings", settings()).apply(extra)

    @Test fun anOlderViewWithNoSettingsReadsAsNothingAllowed() {
        val g = parseGroups(JSONArray().put(JSONObject().put("id", "g1").put("members", 2).put("member", true))).single()
        assertFalse(g.canChangeSettings); assertFalse(g.canTurnOnCollective); assertFalse(g.canVoteSettings)
        assertEquals("member", g.myRole); assertTrue(g.settingsVotes.isEmpty())
    }

    @Test fun theSuperAdminsPermissionsAndSettingsAreRead() {
        val g = parseGroups(JSONArray().put(group {
            put("my_role", "superadmin").put("can_change_settings", true).put("can_turn_on_collective", true)
        })).single()
        assertEquals("superadmin", g.myRole)
        assertTrue(g.canChangeSettings); assertTrue(g.canTurnOnCollective)
        assertEquals(GroupSettings(independentApproval = true, groupRevoking = true, groupScramble = false, rejectionReview = false, minutes = 5), g.settings)
    }

    @Test fun adminButtonsComeFromTheEngineNotFromTheRole() {
        val g = parseGroups(JSONArray().put(group {
            put("people", JSONArray()
                .put(JSONObject().put("key", "aa").put("name", "You").put("role", "admin").put("me", true))
                .put(JSONObject().put("key", "bb").put("name", "Bo").put("role", "member").put("me", false).put("can_make_admin", true))
                .put(JSONObject().put("key", "cc").put("name", "Cat").put("role", "admin").put("me", false).put("can_remove_admin", true)))
        })).single()
        assertEquals(listOf(false, true, false), g.people.map { it.canMakeAdmin })
        assertEquals(listOf(false, false, true), g.people.map { it.canRemoveAdmin })
    }

    @Test fun anOpenSettingsVoteIsReadWithItsCounts() {
        val g = parseGroups(JSONArray().put(group {
            put("collective", true).put("settings", settings(review = true)).put("can_vote_settings", true)
            put("settings_votes", JSONArray().put(JSONObject().put("proposal", "p1").put("settings", settings(review = false))
                .put("supporters", 1).put("threshold", 2).put("voted", false).put("can_vote", true)))
        })).single()
        val v = g.settingsVotes.single()
        assertEquals("p1", v.proposal); assertEquals(1, v.supporters); assertEquals(2, v.threshold)
        assertTrue(v.canVote); assertFalse(v.voted); assertFalse(v.settings.rejectionReview)
    }

    @Test fun settingsAreDescribedInPlainWords() {
        val s = GroupSettings(independentApproval = true, groupRevoking = false, groupScramble = true, rejectionReview = false, minutes = 1)
        val lines = settingLines(s)
        assertTrue(lines.contains("Type: normal group (admins)"))
        assertTrue(lines.contains("Removing people by vote: off"))
        assertTrue(lines.contains("Time to answer a newcomer: 1 minute"))
        val collective = settingLines(s.copy(rejectionReview = true, minutes = 15))
        assertTrue(collective.containsAll(listOf("Type: collective (no admins)", "Time to answer a newcomer: 15 minutes")))
        assertTrue("scramble is not shown until it works", (lines + collective).none { it.contains("scramble", ignoreCase = true) })
    }

    @Test fun aVoteIsDescribedByWhatItChanges() {
        val now = GroupSettings(true, true, false, rejectionReview = true, minutes = 5)
        assertEquals("Go back to a normal group with admins", describeChange(now, now.copy(rejectionReview = false)))
        assertEquals("Turn group scramble on (it has no effect yet), set the time to answer a newcomer to 15 minutes", describeChange(now, now.copy(groupScramble = true, minutes = 15)))
        assertEquals("No change", describeChange(now, now))
    }
}
