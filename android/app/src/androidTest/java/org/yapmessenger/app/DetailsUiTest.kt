package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The group details page, its Group settings screen and the contact info page. */
@RunWith(AndroidJUnit4::class)
class DetailsUiTest {
    @get:Rule val compose = createComposeRule()

    private val settings = GroupSettings(independentApproval = true, groupRevoking = true, groupScramble = false, rejectionReview = false, minutes = 5)
    private val people = listOf(
        GroupPerson("me", "You", "superadmin", me = true),
        GroupPerson("k2", "Priya", "member", me = false))
    private fun group() = SecureGroup("g1", 2, true, me = "me", people = people, settings = settings, myRole = "superadmin",
        canChangeSettings = true, canEditInfo = true)

    /** Details first; the Group settings row swaps in the settings screen, and its back arrow returns. */
    private fun showGroup(changed: MutableList<String> = mutableListOf(), actions: MutableList<String> = mutableListOf()) {
        compose.setContent {
            YapTheme {
                var settingsOpen by androidx.compose.runtime.remember { mutableStateOf(false) }
                if (settingsOpen) GroupSettingsScreenContent(group(), back = { settingsOpen = false },
                    onChangeSettings = { changed += it.keys().asSequence().joinToString() })
                else RealGroupDetailsContent(group = group(), groupPhoto = null, hideNames = false, messages = emptyList(), images = emptyMap(),
                    back = {}, message = { actions += "message" }, invite = { actions += "invite" }, edit = { actions += "edit" },
                    openSettings = { settingsOpen = true })
            }
        }
    }

    @Test fun theDetailsPageHasThreeRoundActionsAndASettingsSummary() {
        val actions = mutableListOf<String>()
        showGroup(actions = actions)
        compose.onNodeWithText("Message").performClick()
        compose.onNodeWithText("Invite").performClick()
        compose.onNodeWithText("Edit").performClick()
        assertEquals(listOf("message", "invite", "edit"), actions)
        compose.onNodeWithText("Invite someone").assertDoesNotExist()
        compose.onNodeWithText("Group settings").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Admins · 5 min to answer").assertIsDisplayed()
        // The long explanations now live on the settings screen only.
        compose.onNodeWithText(GroupRevokingText).assertDoesNotExist()
    }

    @Test fun theGroupSettingsRowOpensTheSettingsScreen() {
        val changed = mutableListOf<String>()
        showGroup(changed)
        compose.onNodeWithText("Group settings").performScrollTo().performClick()
        compose.onNodeWithText("Removing people by vote").assertIsDisplayed()
        compose.onNodeWithText(GroupRevokingText).assertIsDisplayed()
        compose.onNodeWithText("Independent approval").assertIsDisplayed()
        compose.onNodeWithText("Time to answer a newcomer").assertIsDisplayed()
        listOf("1 min", "5 min", "15 min", "30 min", "1 hour").forEach { compose.onNodeWithText(it).assertIsDisplayed() }
        compose.onNodeWithText("1 hour").performClick()
        assertEquals(listOf("minutes"), changed)
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Group settings").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Admins · 5 min to answer").assertIsDisplayed()
    }

    private fun showContact(retired: MutableList<String> = mutableListOf(), cleared: MutableList<String> = mutableListOf(), phase: String = "Paired and verified") {
        compose.setContent {
            YapTheme {
                SecureContactContent(
                    contact = SecureContact("c1", "Ravi", ready = true, phase = phase,
                        fingerprint = "A1B2C3D4E5F60718293A4B5C6D7E8F9011223344556677889900AABBCCDDEEFF", route = ""),
                    share = {}, retireContact = { retired += it }, clearChat = { cleared += it }, back = {}
                )
            }
        }
    }

    @Test fun contactInfoShowsTheRowsAndNoOldWording() {
        showContact()
        compose.onNodeWithText("Contact info").assertIsDisplayed()
        compose.onNodeWithText("Paired and verified").assertIsDisplayed()
        compose.onNodeWithText("Media and files").assertIsDisplayed()
        compose.onNodeWithText("Safety code").assertIsDisplayed()
        compose.onNodeWithText("Compare with Ravi to double-check their key").assertIsDisplayed()
        compose.onNodeWithText("Remove friend").assertIsDisplayed()
        compose.onNodeWithText("Contact identity").assertDoesNotExist()
        compose.onNodeWithText("Retire this session…").assertDoesNotExist()
    }

    @Test fun theSafetyCodeShowsTheFingerprintInGroups() {
        showContact()
        compose.onNodeWithText("A1B2C3D4  E5F60718", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Safety code").performClick()
        compose.onNodeWithText("A1B2C3D4  E5F60718", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Done").performClick()
        compose.onNodeWithText("A1B2C3D4  E5F60718", substring = true).assertDoesNotExist()
    }

    @Test fun removeFriendAndClearChatStillAskFirst() {
        val retired = mutableListOf<String>(); val cleared = mutableListOf<String>()
        showContact(retired, cleared)
        compose.onNodeWithText("Clear this chat").performClick()
        assertEquals(emptyList<String>(), cleared)
        compose.onNodeWithText("Clear chat").performClick()
        assertEquals(listOf("c1"), cleared)
        compose.onNodeWithText("Remove friend").performClick()
        assertEquals(emptyList<String>(), retired)
        compose.onNodeWithText("Remove friend?").assertIsDisplayed()
        compose.onAllNodesWithText("Remove friend").onLast().performClick()
        assertEquals(listOf("c1"), retired)
    }
}
