package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The forward bottom sheet: search, choosing, the limit of five, sending to two chats, and closing. */
@RunWith(AndroidJUnit4::class)
class ForwardScreenUiTest {
    @get:Rule val compose = createComposeRule()
    private var sent: List<String>? = null
    private var left = false

    private val chats = listOf(
        ChatSummary("secure:ana", "Ana", "", lastAt = 900),
        ChatSummary("secure:ben", "Ben", "", lastAt = 800),
        ChatSummary("group:climb", "Climbing club", "", group = true, lastAt = 700),
        ChatSummary("secure:cat", "Cat", "", lastAt = 600),
        ChatSummary("secure:dan", "Dan", "", lastAt = 500),
        ChatSummary("secure:eve", "Eve", "", lastAt = 400),
        ChatSummary("secure:fay", "Fay", "", lastAt = 300),
        ChatSummary("secure:old", "Old pal", "", lastAt = 5),
        ChatSummary("group:gone", "Removed group", "", group = true, removed = true),
        ChatSummary("waiting:x", "Waiting to be let in", "", group = true, waiting = true)
    )

    private fun show() {
        compose.setContent {
            YapTheme { ForwardScreen(chats, setOf("secure:old"), 1, back = { left = true }, send = { sent = it }) }
        }
    }

    private fun recent(name: String) = compose.onNodeWithContentDescription("Recent chat $name")

    @Test fun showsRecentAvatarsThenGroupsAndFriendsAndLeavesOutRemovedAndPending() {
        show()
        compose.onNodeWithText("Forward to…").assertIsDisplayed()
        recent("Ana").assertIsDisplayed()
        compose.onNodeWithText("Groups").assertIsDisplayed()
        compose.onNodeWithText("Friends").assertIsDisplayed()
        compose.onNodeWithText("Removed group").assertDoesNotExist()
        compose.onNodeWithText("Waiting to be let in").assertDoesNotExist()
    }

    @Test fun searchFiltersAsYouTypeWithoutHeadingsOrRecentRow() {
        show()
        compose.onNode(hasSetTextAction()).performTextInput("cl")
        compose.onNodeWithText("Climbing club").assertIsDisplayed()
        compose.onNodeWithText("Ana").assertDoesNotExist()
        recent("Ana").assertDoesNotExist()
        compose.onNodeWithText("Groups").assertDoesNotExist()
        compose.onNode(hasSetTextAction()).performTextReplacement("zzz")
        compose.onNodeWithText("No chats found").assertIsDisplayed()
    }

    @Test fun twoChatsCanBeChosenAndSent() {
        show()
        recent("Ana").performClick()
        recent("Ben").performClick()
        compose.onNodeWithContentDescription("Send to 2 chats").assertIsDisplayed()
        compose.onNodeWithContentDescription("Send to 2 chats").performClick()
        compose.waitUntil(15_000) { sent != null }
        assertEquals(listOf("secure:ana", "secure:ben"), sent)
    }

    @Test fun aChosenChatCanBeRemovedFromTheStrip() {
        show()
        recent("Ana").performClick()
        compose.onNodeWithContentDescription("Send to 1 chat").assertIsDisplayed()
        compose.onAllNodesWithText("Ana").onLast().performClick()
        compose.onNodeWithContentDescription("Send to 1 chat").assertDoesNotExist()
    }

    @Test fun theSixthChatIsRefusedWithAMessage() {
        show()
        listOf("Ana", "Ben", "Climbing club", "Cat", "Dan").forEach { recent(it).performClick() }
        compose.onNodeWithContentDescription("Send to 5 chats").assertIsDisplayed()
        compose.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText("Fay"))
        compose.onNodeWithText("Fay").performClick()
        compose.onNodeWithText("You can forward to up to 5 chats at a time.").assertIsDisplayed()
        compose.onNodeWithContentDescription("Send to 5 chats").assertIsDisplayed()
    }

    @Test fun archivedChatsAreOfferedButComeLast() {
        show()
        compose.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText("Old pal"))
        compose.onNodeWithText("Old pal").assertIsDisplayed()
        compose.onNodeWithText("Archived").assertIsDisplayed()
        recent("Old pal").assertDoesNotExist()
    }

    @Test fun backClosesTheSheetWithoutSending() {
        show()
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
            .performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
        compose.waitUntil(15_000) { left }
        assertNull(sent)
    }
}
