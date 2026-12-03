package org.yapmessenger.app

import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test
import java.util.Random

class GifCodecTest {
    private val limit = SmallPhotoMaxBytes

    /** A few flat colours and a square that moves: small once encoded. */
    private fun movingSquare(w: Int, h: Int, count: Int) = (0 until count).map { t ->
        IntArray(w * h) { i -> val x = i % w; val y = i / w; if (x in (t * 3)..(t * 3 + 9) && y in 5..14) 0xFFFF0000.toInt() else if (y < h / 2) 0xFF204080.toInt() else 0xFF208040.toInt() }
    }

    /** Different random colours in every frame: it hardly compresses, so it is big. */
    private fun noise(w: Int, h: Int, count: Int) = (0 until count).map { t ->
        val r = Random(t.toLong()); IntArray(w * h) { 0xFF000000.toInt() or r.nextInt(0xFFFFFF) }
    }

    private fun close(a: Int, b: Int) = (0..2).all { Math.abs(((a shr (it * 8)) and 255) - ((b shr (it * 8)) and 255)) <= 9 }

    @Test fun framesSurviveWritingAndReading() {
        val frames = movingSquare(40, 30, 6)
        val bytes = writeGif(frames, List(6) { 8 }, 40, 30, 255)
        assertTrue(hasGifHeader(bytes))
        val read = readGifFrames(bytes, 320, 150)!!
        assertEquals(40, read.width); assertEquals(30, read.height); assertEquals(6, read.frames.size)
        assertTrue("every frame shows for 8 hundredths", read.frames.all { it.delayCs == 8 })
        for (f in frames.indices) for (i in frames[f].indices) assertTrue("frame $f pixel $i", close(frames[f][i], read.frames[f].pixels[i]))
    }

    @Test fun theWrittenGifLoopsForEver() {
        val bytes = writeGif(movingSquare(20, 20, 3), List(3) { 10 }, 20, 20, 64)
        assertTrue(String(bytes, Charsets.ISO_8859_1).contains("NETSCAPE2.0"))
        val at = String(bytes, Charsets.ISO_8859_1).indexOf("NETSCAPE2.0")
        assertEquals("loop count 0 means for ever", 0, bytes[at + 11 + 2].toInt() or bytes[at + 11 + 3].toInt())
        assertEquals(0x3B.toByte(), bytes.last())
    }

    @Test fun seeThroughPartsStaySeeThrough() {
        val frames = (0 until 3).map { t -> IntArray(16 * 16) { i -> if (i % 16 == t) 0xFF00FF00.toInt() else 0 } }
        val read = readGifFrames(writeGif(frames, List(3) { 5 }, 16, 16, 16), 320, 150)!!
        for (t in 0 until 3) for (i in 0 until 256) {
            val on = i % 16 == t
            assertEquals("frame $t pixel $i", on, (read.frames[t].pixels[i] ushr 24) == 255)
        }
    }

    @Test fun aLargeGifIsScaledDownAndFramesAreDroppedButTheTimeIsKept() {
        val bytes = writeGif(movingSquare(640, 480, 10), List(10) { 5 }, 640, 480, 255)
        val read = readGifFrames(bytes, 320, 4)!!
        assertEquals(320, read.width); assertEquals(240, read.height)
        assertEquals("ten frames limited to four: every third kept", 4, read.frames.size)
        assertEquals("all the time is still there", 50, read.frames.sumOf { it.delayCs })
    }

    @Test fun aGifOverTheLimitIsShrunkUnderItAndStillAnimates() {
        val big = writeGif(noise(320, 240, 24), List(24) { 6 }, 320, 240, 255)
        assertTrue("the test GIF must start over the limit, was ${big.size}", big.size > limit)
        val small = shrinkGif(big, limit)
        assertNotNull("it should be possible to make it fit", small)
        assertTrue("now ${small!!.size} bytes", small.size <= limit)
        assertTrue(hasGifHeader(small))
        val read = readGifFrames(small, 320, 150)!!
        assertTrue("still an animation, ${read.frames.size} frames", read.frames.size > 1)
        assertTrue(String(small, Charsets.ISO_8859_1).contains("NETSCAPE2.0"))
        assertTrue("it still takes about as long to play: ${read.frames.sumOf { it.delayCs }}", read.frames.sumOf { it.delayCs } >= 24 * 6 - 12)
    }

    @Test fun aGifThatFitsOrCannotBeReadIsHandledCleanly() {
        val fits = writeGif(movingSquare(30, 30, 3), List(3) { 5 }, 30, 30, 32)
        assertTrue(shrinkGif(fits, limit)!!.size <= limit)
        assertNull(shrinkGif("not a gif at all".toByteArray(), limit))
        assertNull(shrinkGif(fits.copyOf(20), limit)) // cut off
        assertNull(shrinkGif(ByteArray(0), limit))
    }

    // ---- types and sizes

    private fun gifOf(bytes: ByteArray, total: Long = bytes.size.toLong()) = PictureToSend(bytes, "image/gif", bytes.size > limit, total, gifLike = true)
    private fun webpAnim(extra: Int = 0): ByteArray { val b = ByteArray(40 + extra); "RIFF".toByteArray().copyInto(b, 0); "WEBP".toByteArray().copyInto(b, 8); "VP8X".toByteArray().copyInto(b, 12); b[20] = 0x02; return b }
    private fun webpOf(bytes: ByteArray) = PictureToSend(bytes, "image/webp", bytes.size > limit, bytes.size.toLong(), gifLike = true)
    private fun actions(files: MutableList<Triple<String, String, ByteArray>>, notices: MutableList<String>) = AttachmentActions(
        pickFile = {}, sendVoice = { _, _ -> }, export = { _, done -> done(null) }, notice = null, dismissNotice = {},
        setNotice = { notices += it }, sendFile = { n, m, b -> files += Triple(n, m, b) })

    @Test fun theSmallestRenditionThatFitsIsChosen() {
        val big = gifOf(ByteArray(900_000).also { "GIF89a".toByteArray().copyInto(it) })
        val smallWebp = webpOf(webpAnim(50_000))
        val smallerGif = gifOf(ByteArray(120_000).also { "GIF89a".toByteArray().copyInto(it) })
        assertSame(smallWebp, chooseRendition(listOf(big, smallWebp)))
        assertSame("the smaller of two that fit", smallWebp, chooseRendition(listOf(big, smallerGif, smallWebp)))
        assertSame("a GIF that fits is sent as it is", smallerGif, chooseRendition(listOf(big, smallerGif)))
        assertSame("nothing fits: the smallest GIF, which can be shrunk", big, chooseRendition(listOf(big, webpOf(webpAnim(2_000_000)))))
        assertNull(chooseRendition(emptyList()))
    }

    @Test fun aBigGifIsShrunkAndSentWithAPreparingStateThatEnds() = runBlocking {
        val big = writeGif(noise(320, 240, 24), List(24) { 6 }, 320, 240, 255)
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>(); val states = mutableListOf<Boolean>()
        deliverPicture(gifOf(big), actions(files, notices), fromKeyboard = true, preparing = { states += it }) { error("a GIF is not a photo") }
        assertEquals(listOf(true, false), states)
        assertEquals(1, files.size)
        assertEquals("image/gif", files[0].second)
        assertTrue(files[0].third.size <= limit)
        assertTrue(readGifFrames(files[0].third, 320, 150)!!.frames.size > 1)
        assertTrue(notices.isEmpty())
    }

    @Test fun aGifThatCannotBeMadeSmallSaysHowBigItWas() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        val huge = PictureToSend(ByteArray(10), "image/gif", tooBig = true, totalBytes = 30L * 1024 * 1024, gifLike = true)
        deliverPicture(huge, actions(files, notices), fromKeyboard = true) { error("no photo") }
        assertTrue(files.isEmpty())
        assertEquals(1, notices.size)
        assertTrue(notices[0], notices[0].contains("30.0 MB") && notices[0].contains("too big"))
    }

    @Test fun anAnimatedWebpOfAGifIsSentAsAGifNotAsASticker() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        deliverPicture(webpOf(webpAnim()), actions(files, notices), fromKeyboard = true) { error("no photo") }
        assertEquals("animation.webp", files.single().first)
        assertTrue(AttachmentRef("x", 3, files[0].first, files[0].second, 1).isGif)
        assertFalse(AttachmentRef("x", 3, files[0].first, files[0].second, 1).isSticker)
        assertEquals("GIF", previewLine(ChatMessage(false, "animation.webp", attachment = AttachmentRef("x", 3, "animation.webp", "image/webp", 1))))
    }
}
