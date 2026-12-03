package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Screen-level checks for the pending-join, removed-group and debug-only UI fixes. */
@RunWith(AndroidJUnit4::class)
class GapUiTest {
    @get:Rule val compose = createComposeRule()

    @Test fun waitingEntryCanBeDismissed() {
        val dismissed = mutableListOf<String>()
        compose.setContent {
            YapTheme {
                ChatsScreen(listOf(ChatSummary("waiting:g1", "Waiting to be let in", "Your request was sent.", group = true, waiting = true)),
                    preview = false, open = {}, newChat = {}, dismissWaiting = { dismissed += it })
            }
        }
        compose.onNodeWithContentDescription("Dismiss this request").performClick()
        assertEquals(listOf("g1"), dismissed)
    }

    @Test fun removedGroupIsListedAndMarkedAndOpens() {
        val opened = mutableListOf<String>()
        compose.setContent {
            YapTheme {
                ChatsScreen(listOf(ChatSummary("group:g2", "Old group", "You were removed from this group.", group = true, removed = true)),
                    preview = false, open = { opened += it }, newChat = {})
            }
        }
        compose.onNodeWithText("Removed").assertIsDisplayed()
        compose.onNodeWithText("Old group").performClick()
        assertEquals(listOf("group:g2"), opened)
    }

    @Test fun settingsShowsRealVersionAndDebugOnlyPreview() {
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, preview = {}) } }
        compose.onNodeWithText("Version ${BuildConfig.VERSION_NAME}", substring = true).assertExists()
        // These tests run in a debug build, where the design preview is offered.
        compose.onNodeWithText("Preview the full design").assertExists()
    }

    @Test fun settingsHidesPreviewWhenNotOffered() {
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, preview = null) } }
        compose.onNodeWithText("Preview the full design").assertDoesNotExist()
    }

    @Test fun tappingTheProfileCardOpensYourProfile() {
        var opened = 0
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, myName = "Sam", openProfile = { opened++ }) } }
        compose.onNodeWithText("Sam").assertIsDisplayed()
        compose.onNodeWithText("Tap to edit profile").performClick()
        assertEquals(1, opened)
        // Settings lives on this page, not behind another one.
        compose.onNodeWithText("Network & connections").assertExists()
    }

    @Test fun pullingTheSettingsSheetDownRevealsAddAFriend() {
        var added = 0
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, myName = "Sam", addFriend = { added++ }) } }
        // No small QR icon on the header any more.
        compose.onNodeWithContentDescription("Add a friend").assertDoesNotExist()
        // A short pull springs back without doing anything.
        compose.onNodeWithText("Tap to edit profile").performTouchInput { swipe(center, center.copy(y = center.y + 60f), 200) }
        compose.waitForIdle()
        assertEquals(0, added)
        // A long pull and release opens Add a friend.
        compose.onNodeWithText("Tap to edit profile").performTouchInput { swipe(center, center.copy(y = center.y + 700f), 300) }
        compose.waitForIdle()
        assertEquals(1, added)
    }

    @Test fun addFriendStaysReachableWithoutPulling() {
        var added = 0
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, myName = "Sam", addFriend = { added++ }) } }
        compose.onNodeWithText("Add a friend").performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick)
        assertEquals(1, added)
    }

    @Test fun yourProfileChangesTheNameAndHasNoSettingsEntries() {
        val saved = mutableListOf<String>()
        compose.setContent {
            YapTheme {
                ProfileContent(name = "Sam", colour = 0, avatarShape = 0, reduceMotion = true, photo = null, photoSaving = false, photoError = "",
                    fingerprint = "abcd1234", onSaveProfile = { n, _, _ -> saved += n }, onPickPhoto = {}, onRemovePhoto = {}, back = {})
            }
        }
        compose.onNodeWithText("Display name").assertDoesNotExist()
        compose.onNodeWithText("Add a friend").assertDoesNotExist()
        compose.onNodeWithText("Settings").assertDoesNotExist()
        compose.onNodeWithContentDescription("Change name").performClick()
        compose.onNode(hasSetTextAction()).performTextReplacement("Alex")
        compose.onNodeWithText("Save name").performClick()
        assertEquals(listOf("Alex"), saved)
    }
}
