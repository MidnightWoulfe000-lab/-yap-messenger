package org.yapmessenger.app

import android.content.ClipDescription
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Paint
import android.media.MediaMetadataRetriever
import android.os.SystemClock
import android.view.inputmethod.EditorInfo
import androidx.activity.ComponentActivity
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.math.abs

@RunWith(AndroidJUnit4::class)
class FlareItemsUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val friends = listOf(FlareFriend("maya", "Maya"))
    private var posted: File? = null
    private var draft: FlareDraft? = null

    @After fun clear() { FlareFiles.clear(context) }

    /** A plain dark blue photo, so anything put on it is easy to find. */
    private fun plain(): ByteArray {
        val picture = Bitmap.createBitmap(900, 1600, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(0, 0, 90)) }
        return ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
    }

    private fun screen(made: FlareDraft = photoDraft()) {
        draft = made
        compose.setContent {
            YapTheme {
                FlarePostScreen(made, { _, _, _, _ ->
                    // Read at once: the screen deletes the draft's files when it goes.
                    posted = FlareOutgoing.file(made).copyTo(File(context.cacheDir, "item-test-posted"), overwrite = true)
                }, {}, friends = friends)
            }
        }
        compose.waitForIdle()
        Thread.sleep(1_000) // The picture is decoded off the test's clock.
        compose.waitForIdle()
    }

    private fun photoDraft() = FlareDraft.fromCamera(FlareKind.Photo, FlareFiles.newFile(context, "jpg").also { it.writeBytes(plain()) }, SystemClock.elapsedRealtime())

    private fun node(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode()
    private fun shows(tag: String) = compose.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()
    private val preview get() = node("flare-preview").boundsInRoot
    private fun centre(id: Int) = node("flare-item-$id").boundsInRoot.center - preview.topLeft

    private fun addEmoji(emoji: String = "😀") {
        compose.onNodeWithContentDescription("Add an emoji or sticker").performClick()
        compose.onNodeWithTag("flare-item-field").performTextInput(emoji)
        compose.waitUntil(5_000) { !shows("flare-item-field") }
        compose.waitForIdle()
    }

    private fun drag(from: Offset, to: Offset, release: Boolean = true) {
        compose.onNodeWithTag("flare-preview").performTouchInput {
            down(from)
            for (step in 1..8) moveTo(from + (to - from) * (step / 8f))
            if (release) up()
        }
        compose.waitForIdle()
    }

    private fun act(id: Int, action: String) {
        val found = node("flare-item-$id").config[SemanticsActions.CustomActions].first { it.label == action }
        compose.runOnUiThread { found.action() }
        compose.waitForIdle()
    }

    @Test fun anEmojiFromTheGridLandsInTheMiddle() {
        screen()
        compose.onNodeWithContentDescription("Add an emoji or sticker").performClick()
        compose.onNodeWithContentDescription("Add 😀").performClick()
        compose.waitUntil(5_000) { !shows("flare-item-grid") }
        assertEquals(listOf("Emoji 😀"), node("flare-item-1").config[SemanticsProperties.ContentDescription])
        assertEquals(preview.width / 2, centre(1).x, 2f)
        assertEquals(preview.height / 2, centre(1).y, 2f)
        assertEquals(
            listOf("Move up", "Move down", "Move left", "Move right", "Bigger", "Smaller", "Turn", "Remove"),
            node("flare-item-1").config[SemanticsActions.CustomActions].map { it.label }
        )
        // It is really drawn there, not only described.
        val drawn = compose.onNodeWithTag("flare-preview").captureToImage().toPixelMap()
        val middle = drawn[drawn.width / 2, drawn.height / 2]
        assertTrue("$middle is the emoji, not the blue picture", middle.red > 0.5f)
    }

    @Test fun anItemIsDraggedAndCannotLeaveThePicture() {
        screen()
        addEmoji()
        val from = centre(1)
        drag(from, Offset(preview.width * 0.25f, preview.height * 0.25f))
        assertEquals(preview.width * 0.25f, centre(1).x, 3f)
        assertEquals(preview.height * 0.25f, centre(1).y, 3f)
        assertFalse(shows("flare-bin"))
        drag(centre(1), Offset(-500f, preview.height * 0.5f))
        val box = node("flare-item-1").boundsInRoot
        assertEquals("its middle stops at the edge", preview.left, box.right - box.width, 2f)
        assertTrue(box.width > 0)
        assertFalse("dragging an item writes no caption", shows("flare-caption"))
    }

    @Test fun twoFingersMakeItBiggerAndTurnIt() {
        screen()
        // A flat red bar, so that a turn can be seen in what is drawn.
        val bar = Bitmap.createBitmap(400, 100, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.RED) }
        fromKeyboard("items-bar.png", "image/png", ByteArrayOutputStream().also { bar.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray())
        compose.waitUntil(15_000) { shows("flare-item-1") }
        val before = node("flare-item-1").boundsInRoot.width
        val at = centre(1)
        compose.onNodeWithTag("flare-preview").performTouchInput {
            down(0, at - Offset(40f, 0f))
            down(1, at + Offset(40f, 0f))
            for (step in 1..9) {
                val angle = step / 9f * (Math.PI / 2).toFloat()
                val reach = 40f + 5f * step
                val out = Offset(kotlin.math.cos(angle) * reach, kotlin.math.sin(angle) * reach)
                updatePointerTo(0, at - out); updatePointerTo(1, at + out); move()
            }
            up(0); up(1)
        }
        compose.waitForIdle()
        assertTrue("bigger", node("flare-item-1").boundsInRoot.width > before * 1.6f)
        val drawn = compose.onNodeWithTag("flare-preview").captureToImage().toPixelMap()
        val reach = (node("flare-item-1").boundsInRoot.width * 0.4f).toInt()
        val x = at.x.toInt(); val y = at.y.toInt()
        assertTrue("the bar now stands upright", drawn[x, y + reach].red > 0.8f && drawn[x, y - reach].red > 0.8f)
        assertTrue(drawn[x + reach, y].red < 0.3f)
        assertFalse(shows("flare-bin"))
        assertFalse("a pinch writes no caption", shows("flare-caption"))
    }

    @Test fun droppingAnItemOnTheBinRemovesIt() {
        screen()
        addEmoji()
        val bin = Offset(preview.width / 2, preview.height - 44 * compose.density.density)
        drag(centre(1), bin, release = false)
        assertTrue(shows("flare-bin"))
        assertEquals("Over the bin", node("flare-bin").config[SemanticsProperties.StateDescription])
        compose.onNodeWithTag("flare-send").assertDoesNotExist()
        compose.onNodeWithTag("flare-preview").performTouchInput { up() }
        compose.waitForIdle()
        assertFalse(shows("flare-item-1"))
        assertFalse(shows("flare-bin"))
        compose.onNodeWithTag("flare-send").assertIsDisplayed()
    }

    @Test fun tenIsTheLimitAndTheButtonSaysSo() {
        screen()
        repeat(10) { addEmoji() }
        assertEquals("Full, 10 added", node("flare-add").config[SemanticsProperties.StateDescription])
        compose.onNodeWithTag("flare-add").performClick()
        assertFalse(shows("flare-item-field"))
        compose.onNodeWithTag("flare-item-notice").assertTextEquals("A flare holds 10 emoji and stickers.")
        act(10, "Remove")
        compose.onNodeWithTag("flare-add").performClick()
        compose.onNodeWithTag("flare-item-field").assertExists()
    }

    @Test fun aScreenReaderMovesSizesTurnsAndRemoves() {
        screen()
        addEmoji()
        val start = node("flare-item-1").boundsInRoot
        act(1, "Move up"); act(1, "Move left")
        assertEquals(start.center.y - preview.height * 0.1f, node("flare-item-1").boundsInRoot.center.y, 2f)
        assertEquals(start.center.x - preview.width * 0.1f, node("flare-item-1").boundsInRoot.center.x, 2f)
        act(1, "Move down"); act(1, "Move right"); act(1, "Bigger")
        assertEquals(start.width * 1.25f, node("flare-item-1").boundsInRoot.width, 2f)
        act(1, "Smaller"); act(1, "Turn")
        assertEquals(start.width, node("flare-item-1").boundsInRoot.width, 2f)
        act(1, "Remove")
        assertFalse(shows("flare-item-1"))
    }

    @Test fun theCaptionStillWorksWithItemsOnThePicture() {
        screen()
        addEmoji()
        compose.onNodeWithTag("flare-preview").performTouchInput { click(Offset(width * 0.2f, height * 0.2f)) }
        compose.onNodeWithTag("flare-caption").performTextInput("Best night")
        compose.onNodeWithTag("flare-caption").performImeAction()
        compose.waitUntil(15_000) { shows("flare-caption-band") }
        compose.waitForIdle()
        // A drag that starts off the item moves the caption and leaves the item.
        val item = centre(1)
        drag(Offset(preview.width * 0.1f, preview.height * 0.8f), Offset(preview.width * 0.1f, preview.height * 0.3f))
        assertEquals(preview.top + preview.height * 0.3f, node("flare-caption-band").boundsInRoot.center.y, preview.height * 0.05f)
        assertEquals(item, centre(1))
        // A drag on the item moves the item and leaves the caption.
        val band = node("flare-caption-band").boundsInRoot
        drag(centre(1), Offset(preview.width / 2, preview.height * 0.7f))
        assertEquals(band, node("flare-caption-band").boundsInRoot)
        assertEquals(preview.height * 0.7f, centre(1).y, 3f)
        // Where they overlap the caption is on top, so the touch is the caption's.
        drag(Offset(preview.width / 2, preview.height * 0.5f), centre(1))
        val under = centre(1)
        compose.onNodeWithTag("flare-preview").performTouchInput { click(under) }
        compose.onNodeWithTag("flare-caption").assertExists()
    }

    // A real one-pixel GIF, as GifUiTest uses.
    private val gif = android.util.Base64.decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7", android.util.Base64.DEFAULT)

    private fun fromKeyboard(name: String, type: String, bytes: ByteArray) {
        val file = File(File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }, name).also { it.writeBytes(bytes) }
        val uri = androidx.core.content.FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)
        compose.onNodeWithTag("flare-add").performClick()
        compose.onNodeWithTag("flare-item-field").performClick()
        compose.waitForIdle()
        compose.runOnIdle {
            val view = compose.activity.currentFocus!!
            val info = EditorInfo()
            val connection = view.onCreateInputConnection(info)!!
            assertTrue("the field must offer pictures to the keyboard", EditorInfoCompat.getContentMimeTypes(info).any { it == type || it == "image/*" || it == "*/*" })
            assertTrue(InputConnectionCompat.commitContent(connection, info, InputContentInfoCompat(uri, ClipDescription("a sticker", arrayOf(type)), null), 0, null))
        }
        compose.waitUntil(15_000) { !shows("flare-item-field") }
        compose.waitForIdle()
    }

    private fun stickerPng(): ByteArray {
        val made = Bitmap.createBitmap(512, 512, Bitmap.Config.ARGB_8888)
        android.graphics.Canvas(made).drawCircle(256f, 256f, 250f, Paint().apply { color = Color.RED })
        return ByteArrayOutputStream().also { made.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    @Test fun aStickerFromTheKeyboardIsAdded() {
        screen()
        fromKeyboard("items-sticker.png", "image/png", stickerPng())
        compose.waitUntil(15_000) { shows("flare-item-1") }
        assertEquals(listOf("Sticker"), node("flare-item-1").config[SemanticsProperties.ContentDescription])
        assertFalse(shows("flare-item-notice"))
    }

    @Test fun aGifIsAddedStillAndSaysSoOnce() {
        screen()
        fromKeyboard("items.gif", "image/gif", gif)
        compose.waitUntil(15_000) { shows("flare-item-1") }
        compose.onNodeWithTag("flare-item-notice").assertTextEquals("Added as a still picture")
    }

    @Test fun whatIsNoPictureIsRefusedInPlainWords() {
        screen()
        fromKeyboard("items-broken.png", "image/png", ByteArray(400) { 7 })
        compose.waitUntil(15_000) { shows("flare-item-notice") }
        compose.onNodeWithTag("flare-item-notice").assertTextEquals("That sticker couldn't be used.")
        assertFalse(shows("flare-item-1"))
    }

    @Test fun hugeAndAnimatedPicturesAreBoundedWhenDecoded() {
        val big = Bitmap.createBitmap(3000, 1500, Bitmap.Config.ARGB_8888)
        val png = ByteArrayOutputStream().also { big.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        FlareItems.decode(png)!!.let { assertEquals(FlareItems.STICKER_EDGE, it.width); assertEquals(360, it.height) }
        val wide = ByteArrayOutputStream().also { Bitmap.createBitmap(5000, 10, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        assertNull("too large to decode at all", FlareItems.decode(wide))
        assertTrue(FlareItems.animated(gif))
        assertFalse(FlareItems.animated(stickerPng()))
    }

    /** Red shows where the sticker was put, in a picture the size of the saved one. */
    private fun assertStickerAt(picture: Bitmap, x: Float, y: Float) {
        fun red(px: Int, py: Int) = picture.getPixel(px, py).let { Color.red(it) > 150 && Color.green(it) < 100 && Color.blue(it) < 120 }
        assertTrue("the sticker is where it was shown", red((picture.width * x).toInt(), (picture.height * y).toInt()))
        assertFalse("and nowhere else", red(picture.width / 2, (picture.height * 0.85f).toInt()))
    }

    private fun placeAndPost() {
        fromKeyboard("items-sticker.png", "image/png", stickerPng())
        compose.waitUntil(15_000) { shows("flare-item-1") }
        drag(centre(1), Offset(preview.width * 0.3f, preview.height * 0.25f))
        compose.onNodeWithTag("flare-send").performClick()
        compose.onNodeWithTag("flare-pick-all").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        compose.waitUntil(60_000) { posted != null }
    }

    @Test fun theSavedPhotoHasTheStickerWhereItWasShown() {
        screen()
        placeAndPost()
        assertStickerAt(BitmapFactory.decodeFile(posted!!.absolutePath), 0.3f, 0.25f)
    }

    @Test fun theSavedClipHasTheStickerOnItsLaterFramesWhereItWasShown() {
        val source = FlareFiles.newFile(context, "mp4")
        FlareClipCaptionTest().master(seconds = 2).copyTo(source, overwrite = true)
        screen(FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime()))
        placeAndPost()
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(posted!!.absolutePath)
            for (at in listOf(0L, 1_500_000L)) assertStickerAt(retriever.getFrameAtTime(at, MediaMetadataRetriever.OPTION_CLOSEST)!!, 0.3f, 0.25f)
        } finally { retriever.release() }
    }

    @Test fun aPhotoWithTenDetailedStickersStillFitsAFlare() {
        val random = java.util.Random(3)
        val sticker = Bitmap.createBitmap(512, 512, Bitmap.Config.ARGB_8888)
        val canvas = android.graphics.Canvas(sticker)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        repeat(900) {
            paint.color = 0xFF000000.toInt() or random.nextInt(0xFFFFFF)
            canvas.drawCircle(random.nextInt(512).toFloat(), random.nextInt(512).toFloat(), 4f + random.nextInt(20), paint)
        }
        var items = emptyList<FlareItem>()
        repeat(10) { items = FlareItems.add(items, sticker = sticker) }
        items = items.mapIndexed { n, it -> it.copy(x = 0.25f + 0.5f * (n % 2), y = 0.1f + 0.2f * (n / 2), size = 0.5f) }
        val made = photoDraft()
        assertNull(FlareOutgoing.make(made, "Ten of them", 0.5f, emptyList(), items = items))
        val out = FlareOutgoing.file(made)
        assertTrue("${out.length()} bytes", out.length() in 1..102_400L)
    }
}
