package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Which group settings controls show to whom. The engine decides; the screen only shows what it says. */
@RunWith(AndroidJUnit4::class)
class GroupToolkitUiTest {
    @get:Rule val compose = createComposeRule()

    private val normal = GroupSettings(independentApproval = true, groupRevoking = true, groupScramble = false, rejectionReview = false, minutes = 5)
    private fun group(role: String, change: Boolean = false, turnOn: Boolean = false, collective: Boolean = false, vote: Boolean = false,
                      settings: GroupSettings = normal, votes: List<GroupSettingsVote> = emptyList()) =
        SecureGroup("g1", 3, true, collective = collective, settings = settings, myRole = role, canChangeSettings = change,
            canTurnOnCollective = turnOn, canVoteSettings = vote, settingsVotes = votes)

    private fun show(g: SecureGroup, changed: MutableList<JSONObject> = mutableListOf(), proposed: MutableList<JSONObject> = mutableListOf(),
                     voted: MutableList<String> = mutableListOf()) {
        compose.setContent { YapTheme { GroupSettingsSection(g, { changed.add(it) }, { proposed.add(it) }, { voted.add(it) }) } }
    }

    @Test fun theSuperAdminSeesTheToolkitSwitches() {
        show(group("superadmin", change = true, turnOn = true))
        listOf("Removing people by vote", "Independent approval", "Collective (rejection review)").forEach {
            compose.onNodeWithContentDescription(it).assertExists()
        }
        compose.onNodeWithText("5 min").assertExists()
        compose.onNodeWithText("Only the SuperAdmin can change these.").assertDoesNotExist()
        // A normal group has no group scramble at all.
        compose.onNodeWithContentDescription("Group scramble").assertDoesNotExist()
        compose.onNodeWithText("Start a vote to turn group scramble on").assertDoesNotExist()
    }

    @Test fun theCollectiveSwitchIsHiddenUntilThereAreTwoMembers() {
        show(group("superadmin", change = true, turnOn = false))
        compose.onNodeWithContentDescription("Independent approval").assertExists()
        compose.onNodeWithContentDescription("Collective (rejection review)").assertDoesNotExist()
    }

    @Test fun turningOnACollectiveAsksFirst() {
        val changed = mutableListOf<JSONObject>()
        show(group("superadmin", change = true, turnOn = true), changed)
        compose.onNodeWithContentDescription("Collective (rejection review)").performClick()
        compose.onNodeWithText("Make this a collective?").assertExists()
        assertTrue(changed.isEmpty())
        compose.onNodeWithText("Make collective").performClick()
        assertEquals(true, changed.single().getBoolean("rejection_review"))
    }

    @Test fun aSwitchSendsOnlyItsOwnChange() {
        val changed = mutableListOf<JSONObject>()
        show(group("superadmin", change = true), changed)
        compose.onNodeWithContentDescription("Independent approval").performClick()
        assertEquals(listOf("independent_approval"), changed.single().keys().asSequence().toList())
        compose.onNodeWithText("15 min").performClick()
        assertEquals(15, changed.last().getInt("minutes"))
    }

    private fun onlyReads(role: String) {
        show(group(role))
        compose.onNodeWithText("Removing people by vote: on").assertExists()
        compose.onNodeWithText("Only the SuperAdmin can change these.").assertExists()
        compose.onAllNodesWithContentDescription("Group scramble").assertCountEquals(0)
        compose.onNodeWithText("5 min").assertDoesNotExist()
        compose.onNodeWithText("Make collective").assertDoesNotExist()
    }

    @Test fun anAdminOnlyReadsTheSettings() = onlyReads("admin")

    @Test fun aMemberOnlyReadsTheSettings() = onlyReads("member")

    @Test fun aCollectiveMemberCanStartTheVoteBackAndBackAnOpenOne() {
        val proposed = mutableListOf<JSONObject>()
        val review = normal.copy(rejectionReview = true)
        show(group("member", collective = true, vote = true, settings = review), proposed = proposed)
        compose.onNodeWithText("Type: collective (no admins)").assertExists()
        compose.onNodeWithContentDescription("Group scramble").assertDoesNotExist()
        compose.onNodeWithText("Start a vote to go back to a normal group").performClick()
        assertEquals(false, proposed.single().getBoolean("rejection_review"))
    }

    @Test fun anOpenVoteShowsItsCountAndCanBeBacked() {
        val voted = mutableListOf<String>()
        val review = normal.copy(rejectionReview = true)
        val open = GroupSettingsVote("p1", normal, 1, 2, voted = false, canVote = true)
        show(group("member", collective = true, vote = true, settings = review, votes = listOf(open)), voted = voted)
        compose.onNodeWithText("Go back to a normal group with admins").assertExists()
        compose.onNodeWithText("1 of 2 votes needed").assertExists()
        compose.onNodeWithText("Start a vote to go back to a normal group").assertDoesNotExist()
        compose.onNodeWithText("Vote yes").performClick()
        assertEquals(listOf("p1"), voted)
    }

    @Test fun aCollectiveCanVoteScrambleOnAndOff() {
        val proposed = mutableListOf<JSONObject>()
        val review = normal.copy(rejectionReview = true)
        show(group("member", collective = true, vote = true, settings = review), proposed = proposed)
        compose.onNodeWithText("Group scramble: off").assertExists()
        compose.onNodeWithText("Start a vote to turn group scramble off").assertDoesNotExist()
        compose.onNodeWithText("Start a vote to turn group scramble on").performClick()
        assertEquals(true, proposed.single().getBoolean("group_scramble"))
    }

    @Test fun aCollectiveWithScrambleOnOffersTheVoteToTurnItOff() {
        val proposed = mutableListOf<JSONObject>()
        val on = normal.copy(rejectionReview = true, groupScramble = true)
        show(group("member", collective = true, vote = true, settings = on), proposed = proposed)
        compose.onNodeWithText("Group scramble: on").assertExists()
        compose.onNodeWithText("Start a vote to turn group scramble off").performClick()
        assertEquals(false, proposed.single().getBoolean("group_scramble"))
    }
}
