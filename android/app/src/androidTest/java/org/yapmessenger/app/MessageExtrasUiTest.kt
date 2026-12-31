package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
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
    private var replyState by mutableStateOf<ReplyTarget?>(null)

    private val density get() = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
    private val thumbs = QuickReactions[0]
    private val messages = listOf(
        ChatMessage(false, "Dinner at eight?", id = 1, createdAt = 1_000, secure = true, msgId = "aa"),
        ChatMessage(true, "Yes please", id = 2, createdAt = 2_000, secure = true, msgId = "bb", replyTo = "aa", replyQuote = "Dinner at eight?",
            reactions = listOf(ReactionRef("them", thumbs), ReactionRef("me", thumbs))),
        ChatMessage(false, "Passing this on", id = 3, createdAt = 3_000, secure = true, msgId = "cc", forwarded = true),
        ChatMessage(true, "hi", id = 4, createdAt = 4_000, secure = true, msgId = "dd"),
        ChatMessage(false, "About something older", id = 5, createdAt = 5_000, secure = true, msgId = "ee", replyTo = "gone", replyQuote = "A message this phone no longer has")
    )

    private fun show(reply: ReplyTarget? = null) {
        replyState = reply
        compose.setContent {
            YapTheme {
                var draft by remember { mutableStateOf("") }
                ConversationScreen(ChatSummary("secure:x", "Friend", "Ready"), messages, preview = false,
                    draft = draft, onDraft = { draft = it }, pending = false, status = "", send = {},
                    back = {}, controls = {}, group = {}, details = {}, maxBytes = 4096, sendEnabled = true, secure = true,
                    replyTo = replyState, onReplyChange = { replied = it; replyState = it },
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

    @Test fun aPlainMessageHasNoQuoteBlock() {
        show()
        // Five messages, two of them replies; the plain ones show nothing.
        compose.onAllNodes(hasContentDescription("Replying to", substring = true)).assertCountEquals(2)
        compose.onNodeWithText("hi").assertIsDisplayed()
    }

    @Test fun longPressSelectsTheMessageAndOffersOnlyTheEmojiRow() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { longClick() }
        compose.onNodeWithText("1 selected").assertIsDisplayed()
        QuickReactions.forEach { compose.onNodeWithContentDescription("React $it").assertIsDisplayed() }
        compose.onNodeWithContentDescription("More emoji").assertIsDisplayed()
        // No list menu: the actions live in the selection bar.
        compose.onNodeWithText("Message details").assertDoesNotExist()
        compose.onNodeWithText("Delete for me").assertDoesNotExist()
        compose.onNodeWithContentDescription("Copy").assertIsDisplayed()
        compose.onNodeWithContentDescription("Message details").assertIsDisplayed()
        compose.onNodeWithContentDescription("Forward").assertIsDisplayed()
        compose.onNodeWithContentDescription("Reply").assertIsDisplayed()
        compose.onNodeWithContentDescription("React ${QuickReactions[2]}").performClick()
        assertEquals("aa" to QuickReactions[2], reacted)
        compose.onNodeWithText("1 selected").assertDoesNotExist()
    }

    @Test fun theSelectionBarRepliesAndForwards() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Reply").performClick()
        assertEquals(ReplyTarget("aa", "Dinner at eight?", "Friend"), replied)
        compose.onNodeWithText("Passing this on").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Forward").performClick()
        assertEquals(listOf("Passing this on"), forwarded)
    }

    @Test fun anyEmojiCanBeChosenFromThePlusButton() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { longClick() }
        compose.onNodeWithContentDescription("More emoji").performClick()
        compose.onNodeWithText("Choose an emoji").assertIsDisplayed()
        compose.onAllNodes(hasSetTextAction()).onLast().performTextInput("ab")
        compose.onNodeWithText("That isn't a single emoji").assertIsDisplayed()
        compose.onNodeWithText("React").assertIsNotEnabled()
        val family = String(intArrayOf(0x1F468, 0x200D, 0x1F469, 0x200D, 0x1F467, 0x200D, 0x1F466), 0, 7)
        compose.onAllNodes(hasSetTextAction()).onLast().performTextReplacement(family)
        compose.onNodeWithText("React").assertIsEnabled().performClick()
        assertEquals("aa" to family, reacted)
    }

    @Test fun swipingRightRepliesAndSwipingLeftForwards() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { swipeRight() }
        assertEquals(ReplyTarget("aa", "Dinner at eight?", "Friend"), replied)
        compose.onNodeWithText("Passing this on").performTouchInput { swipeLeft() }
        assertEquals(listOf("Passing this on"), forwarded)
    }

    @Test fun theEmojiRowSitsNextToTheSelectedMessageOnItsSide() {
        show()
        compose.onNodeWithText("Yes please").performTouchInput { longClick() }
        val bubble = compose.onNodeWithText("Yes please").fetchSemanticsNode().boundsInRoot
        val row = compose.onNodeWithContentDescription("More emoji").fetchSemanticsNode().boundsInRoot
        val near = 40f * density
        val above = kotlin.math.abs(row.bottom - bubble.top) < near
        val below = kotlin.math.abs(row.top - bubble.bottom) < near
        org.junit.Assert.assertTrue("row $row should be right next to the bubble $bubble", above || below)
        // Own messages are on the right, so the row ends where the bubble ends (or at the screen edge).
        org.junit.Assert.assertTrue("row $row should end near the bubble's right side $bubble", kotlin.math.abs(row.right - bubble.right) < near * 2)
    }

    @Test fun theEmojiRowForTheirMessageStartsAtTheirSide() {
        show()
        compose.onNodeWithText("Passing this on").performTouchInput { longClick() }
        val bubble = compose.onNodeWithText("Passing this on").fetchSemanticsNode().boundsInRoot
        val first = compose.onNodeWithContentDescription("React ${QuickReactions[0]}").fetchSemanticsNode().boundsInRoot
        org.junit.Assert.assertTrue("row should start near the bubble's left side", kotlin.math.abs(first.left - bubble.left) < 60f * density)
    }

    @Test fun answeringAMessageOpensTheMessageField() {
        show()
        compose.onAllNodesWithText("Dinner at eight?").onFirst().performTouchInput { swipeRight() }
        compose.waitUntil(15_000) { compose.onAllNodes(hasSetTextAction() and isFocused()).fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun replyAndForwardAreAlsoAccessibilityActions() {
        show()
        val node = compose.onNodeWithText("Passing this on").fetchSemanticsNode()
        val row = generateSequence(node) { it.parent }.first { n -> SemanticsProperties.Selected in n.config }
        val labels = row.config[SemanticsActions.CustomActions].map { it.label }
        assertEquals(listOf("Reply", "Forward"), labels)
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
