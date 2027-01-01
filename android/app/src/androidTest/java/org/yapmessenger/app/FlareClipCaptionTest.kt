package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.media.ExifInterface
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.os.SystemClock
import android.util.Range
import android.util.Size
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CancellationException
import kotlin.math.abs

/**
 * Making the finished photo and clip, with captions, on a real Android system: the clips here are made by the test (a plain colour and a
 * tone, with no camera), put through the app's own encode, and read back.
 */
@RunWith(AndroidJUnit4::class)
class FlareClipCaptionTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val background = Color.rgb(200, 190, 60)

    @Before fun fresh() = FlareFiles.clear(context)

    private fun files() = FlareFiles.folder(context).listFiles().orEmpty().map { it.name }.sorted()

    /**
     * A clip as the camera would leave it: H.264 at [fps] with AAC sound and a rotation. The picture is one colour; with [marker] the
     * stored frame's left quarter is blue, so that the way up can be told.
     */
    internal fun master(width: Int = 640, height: Int = 480, seconds: Int = 2, rotation: Int = 0, fps: Int = 30, marker: Boolean = false, noisy: Boolean = false): File {
        val file = FlareFiles.newFile(context, "mp4")
        val muxer = MediaMuxer(file.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        muxer.setOrientationHint(rotation)
        val picture = MediaFormat.createVideoFormat("video/avc", width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            setInteger(MediaFormat.KEY_BIT_RATE, 3_000_000); setInteger(MediaFormat.KEY_FRAME_RATE, fps); setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
        }
        val sound = MediaFormat.createAudioFormat("audio/mp4a-latm", 16_000, 1).apply {
            setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC); setInteger(MediaFormat.KEY_BIT_RATE, 24_000)
        }
        val random = java.util.Random(7)
        val video = encodeAll(picture, fps * seconds) { codec, index, frame ->
            val image = codec.getInputImage(index)!!
            for (p in 0..2) {
                val plane = image.planes[p]
                val w = if (p == 0) width else width / 2
                val h = if (p == 0) height else height / 2
                for (y in 0 until h) for (x in 0 until w) {
                    val colour = if (marker && x < w / 4) Color.BLUE else background
                    var value = yuv(colour, p)
                    if (noisy && p == 0) value = (value + random.nextInt(17) - 8).coerceIn(16, 235)
                    plane.buffer.put(y * plane.rowStride + x * plane.pixelStride, value.toByte())
                }
            }
            width * height * 3 / 2 to frame * 1_000_000L / fps
        }
        val samples = 16_000 * seconds
        val audio = encodeAll(sound, (samples + 1023) / 1024) { codec, index, block ->
            val buffer = codec.getInputBuffer(index)!!.apply { clear() }.asShortBuffer()
            for (i in 0 until 1024) buffer.put((Math.sin((block * 1024 + i) * 0.17) * 9000).toInt().toShort())
            2048 to block * 1024L * 1_000_000L / 16_000
        }
        val videoTrack = muxer.addTrack(video.first)
        val audioTrack = muxer.addTrack(audio.first)
        muxer.start()
        for ((track, list) in listOf(videoTrack to video.second, audioTrack to audio.second)) for ((info, data) in list) muxer.writeSampleData(track, ByteBuffer.wrap(data), info)
        muxer.stop(); muxer.release()
        return file
    }

    private fun yuv(colour: Int, plane: Int): Int {
        val r = Color.red(colour); val g = Color.green(colour); val b = Color.blue(colour)
        return when (plane) {
            0 -> ((66 * r + 129 * g + 25 * b + 128) shr 8) + 16
            1 -> ((-38 * r - 74 * g + 112 * b + 128) shr 8) + 128
            else -> ((112 * r - 94 * g - 18 * b + 128) shr 8) + 128
        }
    }

    private fun encodeAll(format: MediaFormat, count: Int, fill: (MediaCodec, Int, Int) -> Pair<Int, Long>): Pair<MediaFormat, List<Pair<MediaCodec.BufferInfo, ByteArray>>> {
        val codec = MediaCodec.createEncoderByType(format.getString(MediaFormat.KEY_MIME)!!)
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        codec.start()
        val out = ArrayList<Pair<MediaCodec.BufferInfo, ByteArray>>()
        var result: MediaFormat? = null
        var fed = 0
        var done = false
        val info = MediaCodec.BufferInfo()
        while (!done) {
            if (fed <= count) {
                val index = codec.dequeueInputBuffer(5_000)
                if (index >= 0) {
                    if (fed == count) codec.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                    else fill(codec, index, fed).let { (size, time) -> codec.queueInputBuffer(index, 0, size, time, 0) }
                    fed++
                }
            }
            val index = codec.dequeueOutputBuffer(info, 5_000)
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) result = codec.outputFormat
            else if (index >= 0) {
                // Android 9's sound encoder ends with a leftover buffer stamped 0, which MediaMuxer refuses as out of order.
                val leftover = out.isNotEmpty() && info.presentationTimeUs == 0L
                if (info.size > 0 && !leftover && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                    val data = ByteArray(info.size)
                    codec.getOutputBuffer(index)!!.apply { position(info.offset); get(data) }
                    out += MediaCodec.BufferInfo().apply { set(0, info.size, info.presentationTimeUs, info.flags) } to data
                }
                done = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                codec.releaseOutputBuffer(index, false)
            }
        }
        codec.stop(); codec.release()
        return result!! to out
    }

    private class Facts(
        val width: Int, val height: Int, val rotation: Int, val durationMs: Long, val location: String?,
        val videoMime: String, val audioMime: String?, val tracks: Int, val frames: Int, val frame: Bitmap
    )

    private fun facts(file: File): Facts {
        val extractor = MediaExtractor().apply { setDataSource(file.absolutePath) }
        val formats = (0 until extractor.trackCount).map { extractor.getTrackFormat(it) }
        val video = formats.indexOfFirst { it.getString(MediaFormat.KEY_MIME)!!.startsWith("video/") }
        val audio = formats.firstOrNull { it.getString(MediaFormat.KEY_MIME)!!.startsWith("audio/") }
        extractor.selectTrack(video)
        var frames = 0
        while (extractor.sampleTime >= 0) { frames++; if (!extractor.advance()) break }
        extractor.release()
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(file.absolutePath)
            fun meta(key: Int) = retriever.extractMetadata(key)
            return Facts(
                formats[video].getInteger(MediaFormat.KEY_WIDTH), formats[video].getInteger(MediaFormat.KEY_HEIGHT),
                meta(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toInt() ?: 0, meta(MediaMetadataRetriever.METADATA_KEY_DURATION)!!.toLong(),
                meta(MediaMetadataRetriever.METADATA_KEY_LOCATION), formats[video].getString(MediaFormat.KEY_MIME)!!, audio?.getString(MediaFormat.KEY_MIME),
                formats.size, frames, retriever.getFrameAtTime(500_000, MediaMetadataRetriever.OPTION_CLOSEST)!!
            )
        } finally { retriever.release() }
    }

    private fun close(a: Int, b: Int, by: Int = 45) = abs(Color.red(a) - Color.red(b)) <= by && abs(Color.green(a) - Color.green(b)) <= by && abs(Color.blue(a) - Color.blue(b)) <= by
    private fun dark(c: Int) = Color.red(c) + Color.green(c) + Color.blue(c) < 260
    private fun whites(b: Bitmap, from: Float, to: Float): Int {
        var n = 0
        for (x in 0 until b.width step 2) for (y in (b.height * from).toInt() until (b.height * to).toInt() step 2) b.getPixel(x, y).let { if (Color.red(it) > 200 && Color.blue(it) > 200) n++ }
        return n
    }

    private fun encode(master: File, caption: String, position: Float = 0.5f, codecs: List<ClipVideo> = listOf(ClipVideo.Avc), profile: FlareProfile = FlareProfile.Standard): Pair<File, FlareClipResult> {
        val out = FlareFiles.newFile(context, "out.mp4")
        return out to FlareClipEncoder.encode(master, out, caption, position, codecs, profile)
    }

    @Test fun aCaptionIsBurnedIntoEveryPartOfTheClipAndTheRestSurvives() {
        val source = master(seconds = 3)
        val before = facts(source)
        val (out, result) = encode(source, "Best act of the night")
        val after = facts(out)
        assertEquals("trimmed to 9:16, held sideways", 640 to 360, after.width to after.height)
        assertEquals("video/avc", after.videoMime); assertEquals("audio/mp4a-latm", after.audioMime); assertEquals(2, after.tracks)
        assertTrue("duration ${after.durationMs} against ${before.durationMs}", abs(after.durationMs - before.durationMs) <= 200)
        assertTrue("${after.frames} frames in ${after.durationMs} ms", after.frames <= after.durationMs * 15 / 1000 + 1 && after.frames >= 40)
        assertTrue(out.length() in 1..256_000L); assertEquals(out.length(), result.bytes)
        assertNull(after.location)
        assertTrue("the band darkens the middle", dark(after.frame.getPixel(4, 180)))
        assertTrue("the top is untouched", close(after.frame.getPixel(4, 20), background))
        assertTrue("there is white writing in the band", whites(after.frame, 0.42f, 0.58f) > 30)
        // The band is still there near the end.
        val retriever = MediaMetadataRetriever().apply { setDataSource(out.absolutePath) }
        assertTrue(dark(retriever.getFrameAtTime(2_700_000, MediaMetadataRetriever.OPTION_CLOSEST)!!.getPixel(4, 180)))
        retriever.release()
        assertEquals("nothing is left but the master and the result", listOf(source.name, out.name).sorted(), files())
    }

    @Test fun theClipLooksLikeThePreview() {
        val source = master(seconds = 1)
        val preview = FlareImage.crop(facts(source).frame).copy(Bitmap.Config.ARGB_8888, true)
        FlareCaptions.paint(android.graphics.Canvas(preview), preview.width, preview.height, "Same words here 🎉", 0.3f)
        val result = facts(encode(source, "Same words here 🎉", 0.3f).first).frame
        assertEquals(preview.width to preview.height, result.width to result.height)
        var different = 0
        var total = 0
        for (x in 0 until preview.width step 4) for (y in 0 until preview.height step 4) { total++; if (!close(preview.getPixel(x, y), result.getPixel(x, y), 80)) different++ }
        assertTrue("$different of $total sampled pixels differ", different < total / 50)
    }

    @Test fun theCaptionIsUprightWhateverWayTheFramesAreStored() {
        for (rotation in listOf(90, 180, 270)) {
            val source = master(seconds = 1, rotation = rotation, marker = true)
            val before = FlareImage.crop(facts(source).frame)
            val (out, _) = encode(source, "Up is up", position = 0f)
            val after = facts(out)
            assertEquals("rotation $rotation", rotation, after.rotation)
            assertEquals(before.width to before.height, after.frame.width to after.frame.height)
            assertTrue("$rotation: band at the top", dark(after.frame.getPixel(3, 3)))
            assertTrue("$rotation: writing near the top", whites(after.frame, 0f, 0.15f) > 10)
            assertEquals("$rotation: nothing written near the bottom", 0, whites(after.frame, 0.7f, 1f))
            // Away from the band the picture is where it was: each sampled point matches the master.
            for ((x, y) in listOf(0.05f to 0.5f, 0.95f to 0.5f, 0.5f to 0.93f, 0.05f to 0.93f, 0.95f to 0.93f)) {
                val px = (before.width * x).toInt(); val py = (before.height * y).toInt()
                assertTrue("$rotation at $x,$y", close(before.getPixel(px, py), after.frame.getPixel(px, py)))
            }
        }
    }

    @Test fun aClipWithNoCaptionIsOnlyResized() {
        val source = master(1280, 720, seconds = 1)
        val after = facts(encode(source, "").first)
        assertEquals(854 to 480, after.width to after.height)
        for ((x, y) in listOf(4 to 4, 427 to 240, 4 to 440)) assertTrue(close(after.frame.getPixel(x, y), background))
        assertTrue("30 frames a second become 15, got ${after.frames}", after.frames in 13..16)
    }

    @Test fun aFullFifteenSecondClipFitsAndTheSoundIsCopiedUnchanged() {
        val source = master(seconds = 15, marker = true)
        val started = SystemClock.elapsedRealtime()
        val (out, result) = encode(source, "Fifteen seconds")
        android.util.Log.i("FlareTest", "15 s 640x480: ${SystemClock.elapsedRealtime() - started} ms, $result")
        val after = facts(out)
        assertTrue("${out.length()} bytes", out.length() <= 256_000)
        assertTrue("${after.durationMs} ms", after.durationMs in 14_700..15_100)
        fun sound(file: File): List<Int> {
            val e = MediaExtractor().apply { setDataSource(file.absolutePath) }
            e.selectTrack((0 until e.trackCount).first { e.getTrackFormat(it).getString(MediaFormat.KEY_MIME)!!.startsWith("audio/") })
            val buffer = ByteBuffer.allocate(64 * 1024)
            val list = ArrayList<Int>()
            while (true) {
                val n = e.readSampleData(buffer, 0)
                if (n < 0) break
                list += ByteArray(n).also { buffer.position(0); buffer.get(it, 0, n) }.contentHashCode()
                buffer.clear()
                if (!e.advance()) break
            }
            e.release()
            return list
        }
        val original = sound(source); val copied = sound(out)
        assertTrue("sound packets ${copied.size} of ${original.size}", copied.size >= original.size - 3)
        assertEquals(original.take(copied.size), copied)
    }

    @Test fun aClipThatCannotFitIsRefusedAndLeavesNothing() {
        val source = master(seconds = 2, noisy = true)
        val tiny = FlareProfile.Standard.copy(clipMaxBytes = 7_000)
        val failure = runCatching { encode(source, "No room", profile = tiny) }.exceptionOrNull()
        assertEquals(FlareClipException.Reason.TooBig, (failure as FlareClipException).reason)
        assertEquals(listOf(source.name), files())
    }

    @Test fun cancellingPartWayLeavesOnlyTheMaster() {
        val source = master(seconds = 3)
        val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        var frames = 0
        val failure = runCatching { FlareOutgoing.make(draft, "Stop", 0.5f, listOf(ClipVideo.Avc), { frames > 5 }) { frames++ } }.exceptionOrNull()
        assertTrue("$failure", failure is CancellationException)
        assertEquals(listOf(source.name), files())
    }

    @Test fun aBrokenClipGivesAPlainReasonKeepsTheMasterAndLeavesNothingElse() {
        val source = FlareFiles.newFile(context, "mp4").apply { writeBytes(ByteArray(5_000) { it.toByte() }) }
        val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        assertEquals(FlareOutgoing.CLIP_FAILED, FlareOutgoing.make(draft, "Words", 0.5f, listOf(ClipVideo.Avc)))
        assertEquals(listOf(source.name), files())
    }

    @Test fun theFinishedClipAndPhotoSitBesideTheOriginalUntilDiscarded() {
        val source = master(seconds = 1)
        val clip = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        assertNull(FlareOutgoing.make(clip, "Kept", 0.5f, FlareOutgoing.codecs()))
        assertEquals(listOf(source.name, FlareOutgoing.file(clip).name).sorted(), files())
        FlareOutgoing.discard(clip)
        assertEquals(emptyList<String>(), files())
    }

    /** A camera still: detailed, larger than a flare, with a rotation tag and a camera make. */
    private fun still(noise: Int = 6): File {
        val random = java.util.Random(3)
        val pixels = IntArray(2000 * 1500)
        for (i in pixels.indices) {
            val x = i % 2000; val y = i / 2000
            val base = 120 + (90 * Math.sin(x * 0.02) * Math.cos(y * 0.031)).toInt()
            val v = (base + random.nextInt(noise * 2 + 1) - noise).coerceIn(0, 255)
            pixels[i] = Color.rgb(v, (v + x / 16) % 256, 255 - v)
        }
        val file = FlareFiles.newFile(context, "jpg")
        file.outputStream().use { Bitmap.createBitmap(pixels, 2000, 1500, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.JPEG, 95, it) }
        ExifInterface(file.absolutePath).apply {
            setAttribute(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_ROTATE_90.toString()); setAttribute(ExifInterface.TAG_MAKE, "TestMake"); saveAttributes()
        }
        return file
    }

    @Test fun aStillBecomesAnUprightCaptionedPhotoWithinTheLimits() {
        val original = still()
        val draft = FlareDraft.fromCamera(FlareKind.Photo, original, SystemClock.elapsedRealtime())
        assertNull(FlareOutgoing.make(draft, "Over the crowd", 0.5f, emptyList()))
        val bytes = FlareOutgoing.file(draft).readBytes()
        assertTrue("${bytes.size} bytes", bytes.size <= 102_400)
        assertTrue("WebP in its simple form, on every Android version", FlareImage.isSimpleWebp(bytes))
        assertFalse(FlareImage.hasMetadata(bytes)); assertFalse(String(bytes, Charsets.ISO_8859_1).contains("TestMake"))
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        assertEquals(720 to 1280, decoded.width to decoded.height)
        assertTrue(dark(decoded.getPixel(4, 640)))
        assertTrue(whites(decoded, 0.45f, 0.55f) > 100)
        assertEquals(listOf(original.name, FlareOutgoing.file(draft).name).sorted(), files())
    }

    @Test fun aPictureTooNoisyToFitIsRefusedRatherThanSentOverSize() {
        val original = still(noise = 128)
        val draft = FlareDraft.fromCamera(FlareKind.Photo, original, SystemClock.elapsedRealtime())
        val answer = FlareOutgoing.make(draft, "", 0.5f, emptyList())
        if (answer == null) assertTrue(FlareOutgoing.file(draft).length() <= 102_400)
        else { assertEquals(FlareOutgoing.PHOTO_TOO_BIG, answer); assertEquals(listOf(original.name), files()) }
    }

    @Test fun cameraSizesAreChosenForSharpnessWithoutTheWholeSensor() {
        val jpeg = listOf(Size(4032, 3024), Size(2592, 1944), Size(1920, 1440), Size(640, 480))
        assertEquals(Size(2592, 1944), FlareCamera.chooseStill(jpeg))
        assertEquals("only very large or very small: the smallest large one", Size(4000, 3000), FlareCamera.chooseStill(listOf(Size(8000, 6000), Size(4000, 3000), Size(640, 480))))
        assertEquals(Size(1440, 1080), FlareCamera.choosePreview(listOf(Size(1920, 1080), Size(1440, 1080), Size(640, 480)), Size(2592, 1944)))
        assertEquals(Size(1280, 720), FlareCamera.chooseRecord(listOf(Size(1920, 1080), Size(1280, 720), Size(640, 480))))
        assertEquals(Size(1920, 1080), FlareCamera.chooseRecord(listOf(Size(1920, 1080), Size(640, 480))))
        assertEquals(Size(640, 480), FlareCamera.chooseRecord(listOf(Size(640, 480), Size(320, 240))))
        assertEquals(Range(30, 30), FlareCamera.frameRate(listOf(Range(15, 30), Range(30, 30), Range(15, 15))))
        assertEquals(Range(24, 30), FlareCamera.frameRate(listOf(Range(15, 30), Range(24, 30))))
    }

    private val friends = listOf(FlareFriend("maya", "Maya"))
    private fun sheet(draft: FlareDraft, codecs: () -> List<ClipVideo> = FlareOutgoing::codecs, posted: (String) -> Unit) =
        compose.setContent { YapTheme { FlarePostScreen(draft, { _, caption, _, _ -> posted(caption) }, {}, friends = friends, codecs = codecs) } }

    /** Holds the preparing back until released, so that it can be cancelled or left part way however fast the encoder is. */
    private val held = java.util.concurrent.CountDownLatch(1)
    private val heldCodecs = { held.await(30, java.util.concurrent.TimeUnit.SECONDS); FlareOutgoing.codecs() }
    private fun typeCaption(text: String) {
        compose.onNodeWithTag("flare-aa").performClick()
        compose.onNodeWithTag("flare-caption").performTextInput(text)
        compose.onNodeWithTag("flare-caption").performImeAction()
    }
    private fun send() {
        compose.onNodeWithTag("flare-send").performClick()
        compose.onNodeWithTag("flare-pick-all").performClick()
        compose.onNodeWithTag("flare-post").performClick()
    }
    private fun assertCaptionKept(text: String) {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        compose.onNodeWithTag("flare-aa").performClick()
        compose.onNodeWithText(text).assertExists()
    }

    @Test fun aClipTakesACaptionAndIsReadyWhenPostIsCalled() {
        val source = master(seconds = 2)
        val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        var posted: String? = null
        var ready = 0L
        // The size first: the test thread reads it as soon as it sees [posted].
        sheet(draft) { ready = FlareOutgoing.file(draft).length(); posted = it }
        typeCaption("مرحبا 😀 " + "x".repeat(100))
        send()
        compose.waitUntil(60_000) { posted != null }
        assertEquals(FlareCaptions.MAX_CHARS, FlareCaptions.count(posted!!))
        assertTrue(ready in 1..256_000L)
    }

    @Test fun aFailureKeepsTheClipAndTheCaptionAndSaysWhy() {
        val source = FlareFiles.newFile(context, "mp4").apply { writeBytes(ByteArray(500)) }
        var posted = false
        sheet(FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())) { posted = true }
        typeCaption("Still here")
        send()
        compose.waitUntil(30_000) { compose.onAllNodesWithTag("flare-post-message").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(FlareOutgoing.CLIP_FAILED).assertExists()
        compose.onNodeWithTag("flare-post").assertIsEnabled()
        assertCaptionKept("Still here")
        assertFalse(posted); assertTrue(source.exists())
        assertEquals(listOf(source.name), files())
    }

    /**
     * A real player that is not ready for half a second, as a large clip on a busy phone may not be. A small clip here is prepared
     * before the screen's next frame, which would hide a start asked for too early.
     */
    private class SlowToPrepare : android.media.MediaPlayer() {
        override fun prepareAsync() {
            android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({ runCatching { super.prepareAsync() } }, 500)
        }
    }

    @Test fun theClipOnTheScreenReallyPlaysAndStopsWhileYapIsNotInFront() {
        val source = master(seconds = 3)
        val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        var player: android.media.MediaPlayer? = null
        compose.setContent { YapTheme { FlarePostScreen(draft, { _, _, _, _ -> }, {}, clipPlayer = { SlowToPrepare().also { player = it } }) } }
        fun playing() = runCatching { player?.isPlaying == true }.getOrDefault(false)
        compose.waitUntil(15_000) { playing() && player!!.currentPosition > 300 }
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.STARTED)
        compose.waitUntil(15_000) { !playing() }
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        compose.waitUntil(15_000) { playing() }
    }

    @Test fun cancelStopsTheWorkAndPostsNothing() {
        val source = master(1280, 720, seconds = 8)
        var posted = false
        sheet(FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime()), heldCodecs) { posted = true }
        typeCaption("Not this one")
        send()
        compose.onNodeWithTag("flare-preparing-cancel").performClick()
        compose.onNodeWithTag("flare-preparing").assertDoesNotExist()
        held.countDown()
        compose.waitUntil(30_000) { files() == listOf(source.name) }
        SystemClock.sleep(500)
        assertFalse(posted)
        assertCaptionKept("Not this one")
    }

    @Test fun leavingYapPartWayStopsAndSaysSo() {
        val source = master(1280, 720, seconds = 8)
        var posted = false
        sheet(FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime()), heldCodecs) { posted = true }
        send()
        compose.onNodeWithTag("flare-preparing").assertExists()
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        compose.onNodeWithText("Stopped because you left Yap", substring = true).assertExists()
        held.countDown()
        compose.waitUntil(30_000) { files() == listOf(source.name) }
        assertFalse(posted)
    }

    @Test fun closingTheSheetDeletesTheDraftsFiles() {
        val source = master(seconds = 1)
        var shown by mutableStateOf(true)
        val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
        var posted = false
        compose.setContent { YapTheme { if (shown) FlarePostScreen(draft, { _, _, _, _ -> posted = true }, {}, friends = friends) } }
        send()
        compose.waitUntil(60_000) { posted }
        assertTrue(FlareOutgoing.file(draft).exists())
        compose.runOnIdle { shown = false }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), files())
    }

    /**
     * [media] posted by one phone to another over a loopback link, through the real engine and the platform's inspection, as nearby
     * flares go. Returns what the second phone keeps. Says nothing about radios.
     */
    private fun arrivesNearby(kind: FlareKind, media: ByteArray): ByteArray {
        val root = File(context.cacheDir, "flare-output-mesh").apply { deleteRecursively(); mkdirs() }
        fun host(name: String) = FlareHost(NativeFlareEngine(FlareHost.storeCap(256L shl 20), 1), { File(root, name) }, File(root, "$name-hidden.json"),
            SystemClock::elapsedRealtime, System::currentTimeMillis, storeOff = {}).also { it.start(FlareSwitches(flareOn = true, enhanced = false, nearbyOn = true, internetOn = true)) }
        fun hub(host: FlareHost) = MeshHub(report = {}, changed = {}, record = { _, _, _ -> }, elapsed = { System.nanoTime() / 1_000_000 }, idleTimeoutMs = 300_000, flare = host).also { it.start() }
        fun waitFor(condition: () -> Boolean) {
            val until = SystemClock.elapsedRealtime() + 20_000
            while (!condition()) { check(SystemClock.elapsedRealtime() < until) { "it did not arrive" }; Thread.sleep(20) }
        }
        val from = host("a"); val to = host("b")
        val a = hub(from); val b = hub(to)
        val server = java.net.ServerSocket(0, 1, java.net.InetAddress.getLoopbackAddress())
        val client = java.net.Socket(java.net.InetAddress.getLoopbackAddress(), server.localPort)
        val accepted = server.accept()
        try {
            a.attach(MeshStream(client.getInputStream(), client.getOutputStream(), client), MeshTransport.WIFI, outbound = true)
            b.attach(MeshStream(accepted.getInputStream(), accepted.getOutputStream(), accepted), MeshTransport.WIFI, outbound = false)
            waitFor { a.connections().isNotEmpty() && b.connections().isNotEmpty() }
            Thread.sleep(500)
            val answer = java.util.concurrent.LinkedBlockingQueue<String>()
            from.post(kind, media, SystemClock.elapsedRealtime()) { answer += it ?: "" }
            assertEquals("the engine accepts it", "", answer.poll(20, java.util.concurrent.TimeUnit.SECONDS))
            waitFor { to.heldPosts().size == 1 }
            return to.heldPosts().single().file!!.readBytes()
        } finally {
            a.close(); b.close(); from.close(); to.close()
            client.close(); accepted.close(); server.close(); root.deleteRecursively()
        }
    }

    @Test fun theNewPhotoPathIsAcceptedNearbyAndArrivesUnchanged() {
        for (caption in listOf("", "Over the crowd \uD83C\uDF89")) {
            val draft = FlareDraft.fromCamera(FlareKind.Photo, still(), SystemClock.elapsedRealtime())
            assertNull(FlareOutgoing.make(draft, caption, 0.5f, emptyList()))
            val sent = FlareOutgoing.file(draft).readBytes()
            assertArrayEquals("already in the wire's shape", sent, FlareProbe.plainPhoto(sent))
            val header = FlareProbe.facts(sent) {}
            assertEquals(720 to 1280, header.getInt("width") to header.getInt("height"))
            assertArrayEquals(sent, arrivesNearby(FlareKind.Photo, sent))
            FlareOutgoing.discard(draft)
        }
    }

    @Test fun theNewClipPathIsAcceptedNearbyAlsoWhenTheFramesAreStoredSideways() {
        for ((rotation, caption) in listOf(0 to "", 90 to "", 90 to "Sideways", 270 to "Other way")) {
            val source = master(1280, 720, rotation = rotation, marker = true)
            val draft = FlareDraft.fromCamera(FlareKind.Clip, source, SystemClock.elapsedRealtime())
            assertNull(FlareOutgoing.make(draft, caption, 0.5f, FlareOutgoing.codecs()))
            val sent = FlareOutgoing.file(draft).readBytes()
            val header = FlareProbe.facts(sent) {}
            // The header carries the stored frame's size; the turn travels inside the file.
            assertEquals("rotation $rotation", 854 to 480, header.getInt("width") to header.getInt("height"))
            assertEquals(rotation, facts(FlareOutgoing.file(draft)).rotation)
            assertFalse(header.getBoolean("location"))
            assertArrayEquals(sent, arrivesNearby(FlareKind.Clip, sent))
            FlareOutgoing.discard(draft)
        }
    }
}
