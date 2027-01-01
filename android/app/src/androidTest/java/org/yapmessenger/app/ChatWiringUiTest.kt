package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** What the chat screen asks of the app, through the app's own wiring ([YapAppContent]) with sample data behind it. */
@RunWith(AndroidJUnit4::class)
class ChatWiringUiTest {
    @get:Rule val compose = createComposeRule()

    private fun show(host: PreviewAppHost, chat: String) = compose.setContent {
        YapTheme { YapAppContent(host = host, initialScreen = "conversation", initialSelectedChat = chat) }
    }

    @Test fun confirmingADeleteRemovesAGroupMessage() {
        val host = PreviewAppHost(initialOnboarded = true)
        host.snapshot = host.snapshot.copy(groupChats = mapOf("anfield" to listOf(
            ChatMessage(false, "Delete me please", id = 1, createdAt = 1_760_000_000_000L, sender = "Priya", group = true, msgId = "a1"),
            ChatMessage(true, "Keep me", id = 2, createdAt = 1_760_000_001_000L, group = true, msgId = "a2"))))
        show(host, "group:anfield")
        compose.onNodeWithText("Delete me please").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Delete for me").performClick()
        compose.onNodeWithText("Delete").performClick()
        compose.waitForIdle()
        assertEquals(listOf("Keep me"), host.snapshot.groupChats.getValue("anfield").map { it.body })
        compose.onNodeWithText("Delete me please").assertDoesNotExist()
    }
}
