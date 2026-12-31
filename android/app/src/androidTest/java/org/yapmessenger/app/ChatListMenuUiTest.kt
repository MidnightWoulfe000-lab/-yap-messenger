package org.yapmessenger.app

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The round + opens its choices in place, and the small + makes a tab of chosen chats. */
@RunWith(AndroidJUnit4::class)
class ChatListMenuUiTest {
    @get:Rule val compose = createComposeRule()

    private val chats = listOf(
        ChatSummary("secure:ravi", "Ravi", "Meeting at the café?", "2:28 pm"),
        ChatSummary("group:anfield", "Anfield Crew", "See you at 6.", "2:14 pm", group = true),
        ChatSummary("secure:maya", "Maya", "route_map.pdf", "1:03 pm")
    )

    /** Saves what the screen shows, for looking at by hand; tests do not depend on it. */
    private fun shot(name: String) {
        val dir = InstrumentationRegistry.getInstrumentation().targetContext.getExternalFilesDir(null) ?: return
        // A screenshot the emulator cannot take in time must not fail the test.
        runCatching { File(dir, "$name.png").outputStream().use { compose.onAllNodes(isRoot()).onLast().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it) } }
    }

    @Test fun roundPlusOpensItsChoicesInPlace() {
        var opened = ""
        compose.setContent {
            YapTheme(darkTheme = true) {
                ChatsScreen(chats, preview = false, open = {}, newChat = { opened = "friend" }, newGroup = { opened = "group" }, joinGroup = { opened = "join" })
            }
        }
        compose.onNodeWithText("Join a group").assertDoesNotExist()
        compose.onNodeWithContentDescription("New chat").performClick()
        compose.onNodeWithText("Add a friend").assertIsDisplayed()
        compose.onNodeWithText("New group").assertIsDisplayed()
        compose.onNodeWithText("Join a group").assertIsDisplayed()
        compose.waitForIdle(); shot("menu-open")
        compose.onNodeWithText("New group").performClick()
        assertEquals("group", opened)
        compose.onNodeWithText("Join a group").assertDoesNotExist()
    }

    @Test fun smallPlusMakesATabOfChosenChats() {
        val prefs = ChatPrefs()
        compose.setContent {
            YapTheme(darkTheme = true) {
                ChatsScreen(chats, preview = false, open = {}, newChat = {}, newGroup = {}, joinGroup = {}, prefs = prefs)
            }
        }
        compose.onNodeWithContentDescription("Make a tab").performClick()
        compose.onAllNodes(hasSetTextAction()).onLast().performTextInput("Family")
        compose.onAllNodesWithText("Maya").onLast().performClick()
        compose.waitForIdle(); shot("tab-editor")
        compose.onNodeWithText("Make tab").performClick()
        // The tab is saved once the sheet has slid away, a few frames after the tap.
        compose.waitUntil(15_000) { prefs.customTabs().isNotEmpty() }
        assertEquals(listOf("secure:maya"), prefs.customTabs().single().chats)
        // The new tab is chosen straight away and shows only its chats.
        compose.onNodeWithText("Family").assertIsDisplayed()
        compose.onNodeWithText("Maya").assertIsDisplayed()
        compose.onNodeWithText("Ravi").assertDoesNotExist()
        compose.waitForIdle(); shot("tab-chosen")
    }
}
