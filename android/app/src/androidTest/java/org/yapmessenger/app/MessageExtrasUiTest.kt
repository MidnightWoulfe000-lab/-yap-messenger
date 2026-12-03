package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Replies, reactions and forwarding on the conversation screen, shown on its own with recording callbacks. */
@RunWith(AndroidJUnit4::class)
class MessageExtrasUiTest {
    @get:Rule val compose = createComposeRule()
    private var replied: ReplyTarget? = null
    private var reacted: Pair<String, String>? = null
    private var forwarded: List<String>? = null

    private val thumbs = QuickReactions[0]
    private val messages = listOf(
        ChatMessage(false, "Dinner at eight?", id = 1, createdAt = 1_000, secure = true, msgId = "aa"),
        ChatMessage(true, "Yes please", id = 2, createdAt = 2_000, secure = true, msgId = "bb", replyTo = "aa", replyQuote = "Dinner at eight?",
            reactions = listOf(ReactionRef("them", thumbs), ReactionRef("me", thumbs))),
        ChatMessage(false, "Passing this on", id = 3, createdAt = 3_000, secure = true, msgId = "cc", forwarded = true),
        ChatMessage(false, "About something older", id = 4, createdAt = 4_000, secure = true, msgId = "dd", replyTo = "gone", replyQuote = "A message this phone no longer has")
    )

    private fun show(reply: ReplyTarget? = null) {
        compose.setContent {
            YapTheme {
                var draft by remember { mutableStateOf("") }
                ConversationScreen(ChatSummary("secure:x", "Friend", "Ready"), messages, preview = false,
                    draft = draft, onDraft = { draft = it }, pending = false, status = "", send = {},
                    back = {}, controls = {}, group = {}, details = {}, maxBytes = 4096, sendEnabled = true, secure = true,
                    replyTo = reply, onReplyChange = { replied = it },
                    onReact = { m, e -> reacted = (m.msgId ?: "") to e },
                    onForward = { items -> forwarded = items.map { it.body } })
            }
        }
    }

    @Test fun quoteForwardedLabelAndReactionChipsAreShown() {
        show()
        compose.onNodeWithContentDescription("Replying to Friend: Dinner at eight?").assertIsDisplayed()
        compose.onNodeWithText("Forwarded").assertIsDisplayed()
        // The reply to a message this phone no longer has still shows the sender's copy of the quote.
        compose.onNodeWithContentDescription("Replying to Earlier message: A message this phone no longer has").assertExists()
        compose.onNodeWithContentDescription("2 people reacted $thumbs, tap to remove", substring = true).assertExists()
    }

    @Test fun longPressOffersSixReactionsReplyAndForward() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { longClick() }
        QuickReactions.forEach { compose.onNodeWithContentDescription("React $it").assertIsDisplayed() }
        compose.onNodeWithText("Reply").assertIsDisplayed()
        compose.onNodeWithText("Forward").assertIsDisplayed()
        compose.onNodeWithContentDescription("React ${QuickReactions[2]}").performClick()
        assertEquals("aa" to QuickReactions[2], reacted)
    }

    @Test fun replyAndForwardReportTheMessage() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { longClick() }
        compose.onNodeWithText("Reply").performClick()
        assertEquals(ReplyTarget("aa", "Dinner at eight?", "Friend"), replied)
        compose.onNodeWithText("Passing this on").performTouchInput { longClick() }
        compose.onNodeWithText("Forward").performClick()
        assertEquals(listOf("Passing this on"), forwarded)
    }

    @Test fun myOwnReactionIsMarkedAndTappingItRemovesIt() {
        show()
        compose.onNodeWithText("Yes please").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Remove reaction $thumbs").performClick()
        assertEquals("bb" to "", reacted)
    }

    @Test fun replyBarShowsWhoIsAnsweredAndCanBeCancelled() {
        show(ReplyTarget("aa", "Dinner at eight?", "Friend"))
        compose.onNodeWithText("Replying to Friend").assertIsDisplayed()
        compose.onNodeWithContentDescription("Cancel reply").performClick()
        assertNull(replied)
    }
}
