package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The full-screen forward picker: search, choosing, the limit of five, and sending to two chats. */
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

    @Test fun showsSectionsAndLeavesOutRemovedGroupsAndPendingRequests() {
        show()
        compose.onNodeWithText("Forward to…").assertIsDisplayed()
        compose.onNodeWithText("Recent chats").assertIsDisplayed()
        compose.onNodeWithText("Removed group").assertDoesNotExist()
        compose.onNodeWithText("Waiting to be let in").assertDoesNotExist()
        compose.onNodeWithText("Ana").assertIsDisplayed()
    }

    @Test fun searchFiltersAsYouTypeWithoutHeadings() {
        show()
        compose.onNode(hasSetTextAction()).performTextInput("cl")
        compose.onNodeWithText("Climbing club").assertIsDisplayed()
        compose.onNodeWithText("Ana").assertDoesNotExist()
        compose.onNodeWithText("Recent chats").assertDoesNotExist()
        compose.onNodeWithText("Groups").assertDoesNotExist()
        compose.onNode(hasSetTextAction()).performTextReplacement("zzz")
        compose.onNodeWithText("No chats found").assertIsDisplayed()
    }

    @Test fun twoChatsCanBeChosenRemovedAndSent() {
        show()
        compose.onNodeWithText("Ana").performClick()
        compose.onNodeWithText("Ben").performClick()
        compose.onNodeWithContentDescription("Send to 2 chats").assertIsDisplayed()
        compose.onNodeWithContentDescription("Send to 2 chats").performClick()
        assertEquals(listOf("secure:ana", "secure:ben"), sent)
    }

    @Test fun aChosenChatCanBeRemovedFromTheStrip() {
        show()
        compose.onNodeWithText("Ana").performClick()
        compose.onNodeWithContentDescription("Send to 1 chat").assertIsDisplayed()
        compose.onAllNodesWithText("Ana").onLast().performClick()
        compose.onNodeWithContentDescription("Send to 1 chat").assertDoesNotExist()
    }

    @Test fun theSixthChatIsRefusedWithAMessage() {
        show()
        listOf("Ana", "Ben", "Climbing club", "Cat", "Dan").forEach { compose.onNodeWithText(it).performClick() }
        compose.onNodeWithContentDescription("Send to 5 chats").assertIsDisplayed()
        compose.onNodeWithText("Eve").performClick()
        compose.onNodeWithText("You can forward to up to 5 chats at a time.").assertIsDisplayed()
        compose.onNodeWithContentDescription("Send to 5 chats").assertIsDisplayed()
    }

    @Test fun archivedChatsAreOfferedButComeLast() {
        show()
        compose.onNodeWithText("Old pal").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Archived").assertIsDisplayed()
    }

    @Test fun backLeavesWithoutSending() {
        show()
        compose.onNodeWithContentDescription("Back").performClick()
        assertEquals(true, left)
        assertNull(sent)
    }
}
