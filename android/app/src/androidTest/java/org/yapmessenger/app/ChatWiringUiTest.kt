package org.yapmessenger.app

import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.core.app.ActivityOptionsCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** What the chat screen asks of the app, through the app's own wiring ([YapAppContent]) with sample data behind it. */
@RunWith(AndroidJUnit4::class)
class ChatWiringUiTest {
    @get:Rule val compose = createComposeRule()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    /** Stands in for the camera app: it writes a picture where it was asked to and says yes. */
    private val camera = object : ActivityResultRegistryOwner {
        override val activityResultRegistry = object : ActivityResultRegistry() {
            override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {
                if (contract is ActivityResultContracts.TakePicture) context.contentResolver.openOutputStream(input as Uri)!!.use {
                    Bitmap.createBitmap(40, 30, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.JPEG, 90, it)
                }
                Handler(Looper.getMainLooper()).post { dispatchResult(requestCode, true) }
            }
        }
    }

    private var shown by mutableStateOf(true)
    private fun show(host: PreviewAppHost, chat: String) = compose.setContent {
        if (shown) CompositionLocalProvider(LocalActivityResultRegistryOwner provides camera) {
            YapTheme { YapAppContent(host = host, initialScreen = "conversation", initialSelectedChat = chat) }
        }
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

    @Test fun aCaptionWrittenWhileAMessageIsStillSavingIsSentOnceToItsOwnChat() {
        val host = PreviewAppHost(initialOnboarded = true)
        show(host, "secure:ravi")
        compose.runOnIdle { host.replyTo = ReplyTarget("m0", "the quoted words", "Ravi") }
        compose.onNodeWithContentDescription("Take a photo").performClick()
        compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("Send photo").fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(hasContentDescription("Caption") and hasSetTextAction()).performTextInput("look at this")
        compose.waitUntil(15_000) { compose.onAllNodes(hasContentDescription("Send photo") and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        compose.runOnIdle { host.busy = true }
        compose.onNodeWithContentDescription("Send photo").performClick()
        compose.waitUntil(15_000) { host.photoTargets == listOf("ravi") }
        compose.waitForIdle()
        fun captions() = host.snapshot.history.filter { it.message.body == "look at this" }
        assertTrue("nothing can be sent yet", captions().isEmpty())

        // The person leaves for another chat and starts typing there before the other message is saved.
        compose.onNodeWithContentDescription("Back").performClick()
        compose.onNodeWithText("Maya").performClick()
        compose.onNode(hasSetTextAction()).performTextInput("half written")
        // The screen then goes altogether, as it does when the app lock comes on.
        compose.runOnIdle { shown = false }
        compose.waitForIdle()
        compose.runOnIdle { host.busy = false }
        compose.waitForIdle()

        compose.runOnIdle {
            assertEquals(listOf("ravi"), captions().map { it.contact })
            assertEquals("the quoted words", captions().single().message.replyQuote)
            assertEquals("half written", host.draft)
            assertNull(host.replyTo)
        }
    }
}
