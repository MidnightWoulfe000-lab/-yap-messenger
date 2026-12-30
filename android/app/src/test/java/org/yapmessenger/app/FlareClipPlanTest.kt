package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test
import java.io.File

/** The pure parts of making a finished flare: sizes, bitrates, frame thinning, caption counting and the draft's files. */
class FlareClipPlanTest {
    private val standard = FlareProfile.Standard

    @Test fun theOneProfileHasTheSpecificationsLimits() {
        assertEquals(1280, standard.photoLongEdge); assertEquals(102_400, standard.photoMaxBytes)
        assertEquals(854, standard.clipLongEdge); assertEquals(480, standard.clipShortEdge); assertEquals(15, standard.clipFps)
        assertEquals(256_000, standard.clipMaxBytes)
        assertTrue(standard.audioBitrate in 16_000..24_000)
    }

    @Test fun aMasterIsScaledIntoTheFlareSizeEitherWayRound() {
        assertEquals(854 to 480, FlareClipPlan.fit(1280, 720, 854, 480))
        assertEquals(480 to 854, FlareClipPlan.fit(720, 1280, 854, 480))
        assertEquals(854 to 480, FlareClipPlan.fit(1920, 1080, 854, 480))
        assertEquals(640 to 480, FlareClipPlan.fit(1280, 960, 854, 480))
        assertEquals("a small master is not enlarged", 640 to 480, FlareClipPlan.fit(640, 480, 854, 480))
        for ((w, h) in listOf(1440 to 1080, 1600 to 720, 961 to 539, 2000 to 2000)) {
            val (a, b) = FlareClipPlan.fit(w, h, 854, 480)
            assertTrue("$w x $h", maxOf(a, b) <= 854 && minOf(a, b) <= 480 && a % 2 == 0 && b % 2 == 0)
        }
    }

    @Test fun aShorterClipGetsMoreBitsAndEveryLengthAimsUnderTheCeiling() {
        fun rate(seconds: Int, hevc: Boolean = false): Int {
            val audio = seconds * standard.audioBitrate / 8
            return FlareClipPlan.videoBitrate(256_000, seconds * 1_000_000L, audio, FlareClipPlan.overhead(seconds * 15, seconds * 16), hevc)
        }
        assertTrue(rate(3) > rate(8) && rate(8) > rate(15))
        assertTrue(rate(3) > 500_000)
        for (s in listOf(3, 8, 15)) {
            val total = rate(s).toLong() * s / 8 + s * standard.audioBitrate / 8 + FlareClipPlan.overhead(s * 15, s * 16)
            assertTrue("$s seconds comes to $total", total in 220_000L..236_000L)
        }
        assertEquals(FlareClipPlan.AVC_CEILING, FlareClipPlan.videoBitrate(256_000, 500_000, 0, 0, false).coerceAtMost(FlareClipPlan.AVC_CEILING))
        assertEquals("very short clips stop at the ceiling", FlareClipPlan.HEVC_CEILING, FlareClipPlan.videoBitrate(2_000_000, 1_000_000, 0, 0, true))
        assertEquals(FlareClipPlan.FLOOR, FlareClipPlan.videoBitrate(10_000, 15_000_000, 45_000, 3_000, false))
    }

    @Test fun aSecondGoAsksForLess() {
        val next = FlareClipPlan.retryBitrate(256_000, 100_000, 320_000, 45_000, 6_000)
        assertTrue(next in 30_000..80_000)
        assertTrue("even a file that was barely over gets fewer bits", FlareClipPlan.retryBitrate(256_000, 100_000, 257_000, 45_000, 6_000) < 100_000)
    }

    @Test fun aFileFarOverGetsASmallerPictureToo() {
        assertEquals(1.0, FlareClipPlan.retryScale(256_000, 258_000), 0.0)
        val scale = FlareClipPlan.retryScale(256_000, 477_000)
        assertTrue("$scale", scale in 0.5..0.6)
        assertEquals("never very small", 0.4, FlareClipPlan.retryScale(256_000, 4_000_000), 0.0)
        for (long in 300..854 step 13) { val (w, h) = FlareClipPlan.fit(1280, 720, long, long * 480 / 854); assertTrue("$w x $h", w % 2 == 0 && h % 2 == 0) }
    }

    @Test fun framesAreThinnedEvenlyToFifteenASecond() {
        fun kept(fps: Double, jitter: Long = 0): List<Int> {
            val pacer = FlareClipPlan.Pacer(15)
            return (0 until (fps * 4).toInt()).filter { pacer.keep((it * 1_000_000 / fps).toLong() + if (it % 3 == 1) jitter else 0) }
        }
        assertEquals("every second frame of 30 a second", (0 until 120 step 2).toList(), kept(30.0))
        assertEquals((0 until 120 step 2).toList(), kept(30.0, 4_000))
        assertEquals("15 a second is all kept", 60, kept(15.0).size)
        assertTrue(kept(24.0).size in 59..61)
        assertEquals("a slow camera loses nothing", 40, kept(10.0).size)
        assertTrue(kept(60.0).size in 60..61)
    }

    @Test fun captionsAreCountedByCharactersNotBytesAndNeverCutInHalf() {
        val face = "\uD83D\uDE00"
        assertEquals(80, FlareCaptions.count(face.repeat(80)))
        assertEquals(CaptionCheck.Ok, FlareCaptions.check(face.repeat(80)))
        assertEquals(CaptionCheck.TooLong, FlareCaptions.check(face.repeat(81)))
        assertEquals(face.repeat(80), FlareCaptions.limit(face.repeat(90)))
        assertEquals("a".repeat(79) + face, FlareCaptions.limit("a".repeat(79) + face + face))
        val accented = "a".repeat(79) + "e\u0301"
        assertEquals("a letter and its accent stay together or go together", "a".repeat(79), FlareCaptions.limit(accented))
        assertEquals("one two three", FlareCaptions.clean("  one\ntwo\u0007 \t three "))
        assertEquals(CaptionCheck.Empty, FlareCaptions.check("\u0000\n"))
    }

    @Test fun theJpegCheckRefusesWhatReceiversRefuse() {
        fun segment(marker: Int, size: Int) = byteArrayOf(0xFF.toByte(), marker.toByte(), 0, (size + 2).toByte()) + ByteArray(size)
        val start = byteArrayOf(0xFF.toByte(), 0xD8.toByte())
        val scan = segment(0xDA, 4) + byteArrayOf(1, 2, 0xFF.toByte(), 0, 3, 0xFF.toByte(), 0xD9.toByte())
        val plain = start + segment(0xE0, 14) + segment(0xDB, 8) + segment(0xC0, 8) + segment(0xC4, 8) + scan
        assertTrue(FlareImage.isPlainJpeg(plain))
        val profiled = start + segment(0xE0, 14) + segment(0xE2, 20) + segment(0xDB, 8) + segment(0xC0, 8) + segment(0xFE, 3) + segment(0xC4, 8) + scan
        assertFalse(FlareImage.isPlainJpeg(profiled))
        assertArrayEquals("removing the extra segments leaves the plain file", plain, FlareImage.stripJpegExtras(profiled))
        assertFalse("progressive", FlareImage.isPlainJpeg(start + segment(0xDB, 8) + segment(0xC2, 8) + scan))
        assertFalse("bytes after the end", FlareImage.isPlainJpeg(plain + byteArrayOf(0)))
        assertFalse(FlareImage.isSimpleWebp(plain))
    }

    @Test fun aWebpWithAColourProfileIsCutBackToTheSimpleForm() {
        fun chunk(name: String, size: Int) = name.toByteArray() + byteArrayOf(size.toByte(), 0, 0, 0) + ByteArray(size + size % 2) { 1 }
        fun riff(vararg chunks: ByteArray): ByteArray {
            val body = chunks.fold("WEBP".toByteArray()) { all, c -> all + c }
            return "RIFF".toByteArray() + byteArrayOf(body.size.toByte(), 0, 0, 0) + body
        }
        val plain = riff(chunk("VP8 ", 21))
        assertTrue(FlareImage.isSimpleWebp(plain))
        val profiled = riff(chunk("VP8X", 10), chunk("ICCP", 30), chunk("VP8 ", 21))
        assertFalse(FlareImage.isSimpleWebp(profiled))
        assertArrayEquals(plain, FlareImage.stripWebpExtras(profiled))
        val seeThrough = riff(chunk("VP8X", 10), chunk("ALPH", 8), chunk("VP8 ", 21))
        assertArrayEquals("left for the check to refuse", seeThrough, FlareImage.stripWebpExtras(seeThrough))
    }

    @Test fun aFriendsPhotoIsLabelledFromItsBytes() {
        val jpeg = byteArrayOf(-1, -40, -1, -32, 0, 0)
        assertEquals("image/jpeg", FlareFriendsLimits.mimeFor(FlareKind.Photo, jpeg))
        assertEquals("image/webp", FlareFriendsLimits.mimeFor(FlareKind.Photo, "RIFF....WEBP".toByteArray()))
        assertEquals("video/mp4", FlareFriendsLimits.mimeFor(FlareKind.Clip, jpeg))
        assertNull(FlareFriendsLimits.mimeFor(FlareKind.Photo, ByteArray(0)))
    }

    @Test fun theFinishedFileSitsBesideTheOriginalAndBothAreRemovedTogether() {
        val original = File.createTempFile("flare", ".mp4").apply { writeText("original") }
        val draft = FlareDraft.fromCamera(FlareKind.Clip, original, 0)
        val finished = FlareOutgoing.file(draft)
        assertNotEquals(original, finished); assertEquals(original.parentFile, finished.parentFile)
        finished.writeText("finished")
        FlareOutgoing.discard(draft)
        assertFalse(original.exists()); assertFalse(finished.exists())
    }

    @Test fun aPictureIsTurnedUprightFromTheSensorAndScreen() {
        assertEquals(90, FlareCamera.orientation(90, 0, false))
        assertEquals(0, FlareCamera.orientation(90, 1, false))
        assertEquals(180, FlareCamera.orientation(90, 3, false))
        assertEquals(270, FlareCamera.orientation(270, 0, true))
        assertEquals(0, FlareCamera.orientation(270, 1, true))
    }
}
