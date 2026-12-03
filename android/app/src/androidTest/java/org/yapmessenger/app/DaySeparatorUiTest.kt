package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.time.LocalDate
import java.time.ZoneId
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The conversation screen shows a separator wherever the local day changes, for groups and one-to-one chats. */
@RunWith(AndroidJUnit4::class)
class DaySeparatorUiTest {
    @get:Rule val compose = createComposeRule()
    private val zone = ZoneId.systemDefault()
    private fun at(daysAgo: Long, hour: Int, minute: Int) =
        LocalDate.now(zone).minusDays(daysAgo).atTime(hour, minute).atZone(zone).toInstant().toEpochMilli()

    private fun show(group: Boolean) {
        val messages = listOf(
            ChatMessage(false, "from long ago", id = 1, createdAt = at(12, 9, 0), group = group, secure = !group),
            ChatMessage(false, "last night", id = 2, createdAt = at(1, 20, 52), group = group, secure = !group),
            ChatMessage(true, "just after midnight", id = 3, createdAt = at(0, 0, 22), group = group, secure = !group),
            ChatMessage(false, "later on", id = 4, createdAt = at(0, 0, 45), group = group, secure = !group)
        )
        compose.setContent {
            YapTheme {
                ConversationScreen(ChatSummary(if (group) "group:g" else "secure:x", "test", "", group = group), messages, preview = false,
                    draft = "", onDraft = {}, pending = false, status = "", send = {}, back = {}, controls = {}, group = {}, details = {},
                    maxBytes = 4096, sendEnabled = true, secure = true)
            }
        }
    }

    @Test fun aGroupShowsYesterdayAndTodayNotOneTodayAtTheTop() {
        show(group = true)
        compose.onNodeWithText("YESTERDAY").assertIsDisplayed()
        compose.onNodeWithText("TODAY").assertIsDisplayed()
        compose.onAllNodesWithText("TODAY").assertCountEquals(1)
    }

    @Test fun aOneToOneChatDoesTheSame() {
        show(group = false)
        compose.onNodeWithText("YESTERDAY").assertIsDisplayed()
        compose.onNodeWithText("TODAY").assertIsDisplayed()
    }
}
