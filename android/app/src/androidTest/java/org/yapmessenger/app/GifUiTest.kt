package org.yapmessenger.app

import android.content.ClipDescription
import android.net.Uri
import android.view.inputmethod.EditorInfo
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import androidx.compose.ui.unit.dp
import java.io.File

@RunWith(AndroidJUnit4::class)
class GifUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    // A real one-pixel GIF.
    private val gifBytes = android.util.Base64.decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7", android.util.Base64.DEFAULT)
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private fun gifFile() = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "keyboard-test.gif").also { it.writeBytes(gifBytes) }
    /** A content address, as a keyboard hands over (a file address is refused by the platform). */
    private fun gifUri() = androidx.core.content.FileProvider.getUriForFile(context, context.packageName + ".fileprovider", gifFile())

    private val sent = mutableListOf<Triple<String, String, ByteArray>>()
    private val notices = mutableListOf<String>()
    private fun actions(export: (AttachmentRef, (File?) -> Unit) -> Unit = { _, done -> done(null) }) = AttachmentActions(
        pickFile = {}, sendVoice = { _, _ -> }, export = export, notice = null, dismissNotice = {},
        setNotice = { notices += it }, sendFile = { name, mime, bytes -> sent += Triple(name, mime, bytes) })

    @Test fun aGifHandedOverByTheKeyboardIsSentAsAGif() {
        val actions = actions()
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions) {
                    var draft by remember { mutableStateOf("") }
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), false, draft, { draft = it }, false, "", {}, {}, {}, {}, {}, secure = true,
                        onPicture = { uri, type -> runBlocking { deliverPicture(readPicture(context, uri, type), actions) { error("a GIF is not a photo") } } })
                }
            }
        }
        compose.onNode(hasSetTextAction()).performClick()
        compose.waitForIdle()
        compose.runOnIdle {
            val view = compose.activity.currentFocus!!
            val info = EditorInfo()
            val connection = view.onCreateInputConnection(info)!!
            // The field tells the keyboard it takes GIFs, which is what makes Gboard's GIF tab offer Yap.
            assertTrue("the field must offer image/gif to the keyboard", EditorInfoCompat.getContentMimeTypes(info).any { it == "image/gif" || it == "image/*" || it == "*/*" })
            val content = InputContentInfoCompat(gifUri(), ClipDescription("a gif", arrayOf("image/gif")), null)
            assertTrue(InputConnectionCompat.commitContent(connection, info, content, 0, null))
        }
        compose.waitForIdle()
        assertEquals(1, sent.size)
        assertEquals("image/gif", sent[0].second)
        assertArrayEquals(gifBytes, sent[0].third)
        assertTrue(notices.isEmpty())
    }

    @Test fun theDesignPreviewHasNoFieldToReceiveAnything() {
        compose.setContent {
            YapTheme {
                ConversationScreen(ChatSummary("maya", "Maya", ""), emptyList(), true, "", {}, false, "", {}, {}, {}, {}, {}, onPicture = { _, _ -> error("the preview sends nothing") })
            }
        }
        compose.onAllNodes(hasSetTextAction()).assertCountEquals(0)
    }

    @Test fun aGifInTheChatShowsAsAGifWithNoFileCard() {
        val file = gifFile()
        val message = ChatMessage(false, "animation.gif", id = 1, createdAt = 1_760_000_000_000L, sender = "Sam", fileName = "animation.gif", fileSize = "1 KB",
            attachment = AttachmentRef("g1", 3, "animation.gif", "image/gif", gifBytes.size.toLong(), state = 3, encryptedSize = 100))
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions(export = { _, done -> done(file) })) {
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), listOf(message), false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true)
                }
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("GIF", substring = true).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("animation.gif").assertDoesNotExist()
    }

    @Test fun aReceivedStickerIsDrawnWithoutABubbleAtAboutOneHundredAndSixtyDp() {
        val file = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "sticker-test.png")
        val bitmap = android.graphics.Bitmap.createBitmap(64, 64, android.graphics.Bitmap.Config.ARGB_8888) // fully transparent
        file.outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        val sticker = ChatMessage(false, "sticker.png", id = 1, createdAt = 1_760_000_000_000L, sender = "Sam", fileName = "sticker.png", fileSize = "1 KB",
            attachment = AttachmentRef("s1", 3, "sticker.png", "image/png", file.length(), state = 3, encryptedSize = 100))
        val text = ChatMessage(false, "hello", id = 2, createdAt = 1_760_000_001_000L, sender = "Sam")
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions(export = { _, done -> done(file) })) {
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), listOf(sticker, text), false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true)
                }
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodesWithContentDescription("Sticker").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Sticker").assertWidthIsEqualTo(160.dp).assertHeightIsEqualTo(160.dp)
        compose.onAllNodesWithTag("no-bubble").assertCountEquals(1)
        compose.onAllNodesWithTag("bubble").assertCountEquals(1) // only the text message has one
        compose.onNodeWithText("sticker.png").assertDoesNotExist()
    }
}
