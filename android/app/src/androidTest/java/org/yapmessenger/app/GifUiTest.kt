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
                        onPicture = { uri, types -> runBlocking { deliverPicture(chooseRendition(readPictureOptions(context, uri, types)), actions, fromKeyboard = true) { error("a GIF is not a photo") } } })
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
        compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("GIF", substring = true).fetchSemanticsNodes().isNotEmpty() }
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
        compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("Sticker").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Sticker").assertWidthIsEqualTo(160.dp).assertHeightIsEqualTo(160.dp)
        compose.onAllNodesWithTag("no-bubble").assertCountEquals(1)
        compose.onAllNodesWithTag("bubble").assertCountEquals(1) // only the text message has one
        compose.onNodeWithText("sticker.png").assertDoesNotExist()
    }

    private fun noisyGif(frames: Int): ByteArray {
        val r = java.util.Random(7)
        val pictures = (0 until frames).map { IntArray(320 * 240) { 0xFF000000.toInt() or r.nextInt(0xFFFFFF) } }
        return writeGif(pictures, List(frames) { 6 }, 320, 240, 255)
    }

    @Test fun aGifThePhoneCanPlayIsDecodedAsAnAnimation() {
        val file = File(context.cacheDir, "codec-test.gif").also { it.writeBytes(writeGif((0 until 4).map { t -> IntArray(40 * 30) { i -> if (i % 40 == t) -0xFF0100 else -0xDFBF80 } }, List(4) { 8 }, 40, 30, 16)) }
        val picture = loadGif(file)!!
        assertTrue("the phone's own decoder sees a looping animation in the GIF this app writes", picture.animated)
        picture.release()
    }

    @Test fun aBigGifFromTheKeyboardIsShrunkAndSentUnderTheLimit() {
        val big = noisyGif(20)
        assertTrue("the test GIF starts over the limit: ${big.size}", big.size > SmallPhotoMaxBytes)
        val file = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "big-keyboard-test.gif").also { it.writeBytes(big) }
        val uri = androidx.core.content.FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)
        val actions = actions()
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions) {
                    var draft by remember { mutableStateOf("") }
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), false, draft, { draft = it }, false, "", {}, {}, {}, {}, {}, secure = true,
                        onPicture = { u, types -> runBlocking { deliverPicture(chooseRendition(readPictureOptions(context, u, types)), actions, fromKeyboard = true) { error("a GIF is not a photo") } } })
                }
            }
        }
        compose.onNode(hasSetTextAction()).performClick()
        compose.waitForIdle()
        compose.runOnIdle {
            val view = compose.activity.currentFocus!!
            val info = EditorInfo()
            val connection = view.onCreateInputConnection(info)!!
            assertTrue(InputConnectionCompat.commitContent(connection, info, InputContentInfoCompat(uri, ClipDescription("a big gif", arrayOf("image/gif")), null), 0, null))
        }
        compose.waitForIdle()
        assertEquals("one GIF sent: $notices", 1, sent.size)
        assertEquals("image/gif", sent[0].second)
        assertTrue("sent ${sent[0].third.size} bytes", sent[0].third.size <= SmallPhotoMaxBytes)
        val shown = File(context.cacheDir, "shrunk-check.gif").also { it.writeBytes(sent[0].third) }
        assertTrue("and the phone still plays it as an animation", loadGif(shown)!!.animated)
        assertTrue(notices.isEmpty())
    }

    @Test fun aGifTheDecoderCannotReadShowsAMessageNotABlankOrACrash() {
        val broken = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "broken.gif").also { it.writeBytes("GIF89a".toByteArray() + ByteArray(100)) }
        val message = ChatMessage(false, "animation.gif", id = 1, createdAt = 1_760_000_000_000L, sender = "Sam", fileName = "animation.gif", fileSize = "1 KB",
            attachment = AttachmentRef("g2", 3, "animation.gif", "image/gif", 106, state = 3, encryptedSize = 100))
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions(export = { _, done -> done(broken) })) {
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), listOf(message), false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true)
                }
            }
        }
        compose.waitUntil(15_000) { compose.onAllNodesWithText("The GIF could not be opened").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun thePreparingNoteIsShownWhileAGifIsBeingMadeSmaller() {
        compose.setContent {
            YapTheme { ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true, busyNote = PreparingGifMessage) }
        }
        compose.onNodeWithText("Preparing GIF…").assertIsDisplayed()
    }
}
