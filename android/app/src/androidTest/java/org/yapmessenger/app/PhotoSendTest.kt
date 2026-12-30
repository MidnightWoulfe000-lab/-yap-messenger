package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.content.FileProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.Random

/** Ordinary phone photos are several megabytes. They must be scaled and compressed, never refused for being big. */
@RunWith(AndroidJUnit4::class)
class PhotoSendTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private val files = mutableListOf<Triple<String, String, ByteArray>>()
    private val notices = mutableListOf<String>()
    private fun actions() = AttachmentActions(pickFile = {}, sendVoice = { _, _ -> }, export = { _, done -> done(null) }, notice = null, dismissNotice = {},
        setNotice = { notices += it }, sendFile = { n, m, b -> files += Triple(n, m, b) })

    /** A photo of [w] x [h] pixels of random colour, which JPEG cannot squeeze: it comes out several megabytes. */
    private fun bigJpeg(name: String, w: Int = 3000, h: Int = 2000): File {
        val random = Random(1)
        val pixels = IntArray(w * h) { 0xFF000000.toInt() or random.nextInt(0xFFFFFF) }
        val bitmap = Bitmap.createBitmap(pixels, w, h, Bitmap.Config.ARGB_8888)
        return File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, name).also { f -> f.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 100, it) } }
    }
    private fun uriOf(file: File) = FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)

    @Test fun aSixMegabytePhotoFromTheGalleryIsSentAsAJpegUnderTheLimit() {
        val file = bigJpeg("six-mb.jpg")
        assertTrue("the test photo must be big, was ${file.length()}", file.length() > 5_000_000)
        var sent: ByteArray? = null
        runBlocking { deliverChosenPicture(context, uriOf(file), actions()) { sent = it } }
        val jpeg = sent!!
        assertTrue("sent ${jpeg.size} bytes", jpeg.size <= SmallPhotoMaxBytes)
        assertTrue("it is a JPEG", jpeg[0] == 0xFF.toByte() && jpeg[1] == 0xD8.toByte())
        val shape = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size, it) }
        assertTrue("scaled to at most 1600 pixels: ${shape.outWidth}", maxOf(shape.outWidth, shape.outHeight) <= 1600)
        assertTrue("not sent as a file", files.isEmpty())
        assertTrue("no refusal: $notices", notices.isEmpty())
    }

    @Test fun aGifChosenInTheGalleryStillGoesAsAGif() {
        val gif = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "chosen.gif")
            .also { it.writeBytes(android.util.Base64.decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7", android.util.Base64.DEFAULT)) }
        runBlocking { deliverChosenPicture(context, uriOf(gif), actions()) { error("a GIF is not a photo") } }
        assertEquals("image/gif", files.single().second)
    }

    @Test fun aFileThatIsNotAPictureSaysSoAndSendsNothing() {
        val junk = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, "junk.jpg").also { it.writeBytes(ByteArray(500) { 7 }) }
        runBlocking { deliverChosenPicture(context, uriOf(junk), actions()) { error("nothing to send") } }
        assertEquals(listOf(PictureNotReadMessage), notices)
    }

    // ---- the camera's preview

    private fun photo(name: String, w: Int, h: Int) = File(context.cacheDir, name).also { f ->
        Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { it.eraseColor(android.graphics.Color.rgb(40, 120, 200)) }.compress(Bitmap.CompressFormat.JPEG, 80, f.outputStream())
    }

    private fun previewShowsSendAndSends(file: File) {
        var caption: String? = null
        // The app's window draws edge to edge and resizes for the keyboard; a bare test window would instead slide
        // the whole page up while the caption is typed, taking the top buttons off the screen.
        compose.runOnUiThread {
            compose.activity.enableEdgeToEdge()
            @Suppress("DEPRECATION") compose.activity.window.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        }
        compose.setContent { YapTheme { CapturePreview(file, onSend = { caption = it }, onRetake = {}, onCancel = {}) } }
        compose.onNodeWithContentDescription("Send photo").assertIsDisplayed()
        compose.onNode(hasContentDescription("Caption") and hasSetTextAction()).assertIsDisplayed()
        compose.waitUntil(15_000) { runCatching { compose.onNodeWithContentDescription("Send photo").assertIsEnabled() }.isSuccess }
        compose.onNode(hasContentDescription("Caption") and hasSetTextAction()).performTextInput("look")
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Send photo").performClick()
        compose.waitForIdle()
        assertEquals("look", caption)
        // The page is nudged up for a moment while the keyboard arrives; it settles with the top buttons on screen.
        compose.waitUntil(15_000) { runCatching { compose.onNodeWithContentDescription("Discard the photo").assertIsDisplayed() }.isSuccess }
        compose.onNodeWithText("Retake").assertIsDisplayed()
    }

    @Test fun aLandscapePhotoPreviewShowsTheCaptionFieldAndSendButton() = previewShowsSendAndSends(photo("landscape.jpg", 1600, 900))
    @Test fun aPortraitPhotoPreviewShowsTheCaptionFieldAndSendButton() = previewShowsSendAndSends(photo("portrait.jpg", 900, 1600))

    @Test fun theBarIsInsideTheScreenWhateverTheShapeOfThePhoto() {
        val file = photo("wide.jpg", 4000, 600)
        compose.setContent { YapTheme { CapturePreview(file, {}, {}, {}) } }
        val screen = compose.onRoot().fetchSemanticsNode().boundsInRoot
        val send = compose.onNodeWithContentDescription("Send photo").fetchSemanticsNode().boundsInRoot
        assertTrue("the send button ($send) is inside the screen ($screen)", send.bottom <= screen.bottom && send.top >= screen.top && send.right <= screen.right)
    }

    @Test fun aPhotoTakenWithTheCameraIsScaledUnderTheLimitWhenSent() {
        val file = bigJpeg("camera-like.jpg")
        val jpeg = preparePhoto(context, android.net.Uri.fromFile(file))!!
        assertTrue(jpeg.size <= SmallPhotoMaxBytes)
    }
}
