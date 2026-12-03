package org.yapmessenger.app

import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class GifLogicTest {
    private val header = "GIF89a".toByteArray(Charsets.US_ASCII) + ByteArray(20)
    private fun gif(state: Int = 3) = AttachmentRef("g1", 3, "animation.gif", "image/gif", 900, state = state)
    private fun actions(files: MutableList<Triple<String, String, ByteArray>>, notices: MutableList<String>) = AttachmentActions(
        pickFile = {}, sendVoice = { _, _ -> }, export = { _, done -> done(null) }, notice = null, dismissNotice = {},
        setNotice = { notices += it }, sendFile = { name, mime, bytes -> files += Triple(name, mime, bytes) })

    @Test fun aGifAttachmentIsRecognisedByItsKindAndType() {
        assertTrue(gif().isGif)
        assertTrue(AttachmentRef("g", 3, "x", "IMAGE/GIF", 1).isGif)
        assertFalse("a photo is not a GIF", AttachmentRef("p", 1, "photo.jpg", "image/jpeg", 1).isGif)
        assertFalse("a PDF is not a GIF", AttachmentRef("f", 3, "a.pdf", "application/pdf", 1).isGif)
        assertFalse("a voice note is not a GIF", AttachmentRef("v", 2, "v.m4a", "audio/mp4", 1).isGif)
    }

    @Test fun aGifIsPreviewedAsGifNeverByItsFileName() {
        val message = ChatMessage(false, "animation.gif", attachment = gif())
        assertEquals("GIF", previewLine(message))
        assertEquals("GIF", attachmentLabel(3, "image/gif"))
        assertEquals("File", attachmentLabel(3, "application/pdf"))
        assertEquals("File", attachmentLabel(3))
        assertEquals("Photo", attachmentLabel(1, "image/jpeg"))
        assertEquals("plain text stays as it is", "hello", previewLine(ChatMessage(true, "hello")))
    }

    @Test fun theGifHeaderIsWhatDecidesNotTheDeclaredType() {
        assertTrue(looksLikeGif(header))
        assertTrue(looksLikeGif("GIF87a".toByteArray() + ByteArray(4)))
        assertFalse(looksLikeGif("GIF90a".toByteArray() + ByteArray(4)))
        assertFalse(looksLikeGif(byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 0, 0, 0, 0)))
        assertFalse(looksLikeGif(ByteArray(0)))
    }

    @Test fun aGifIsSentWholeAsAFileSoItStaysAnimated() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        var photos = 0
        deliverPicture(PictureToSend(header, "image/gif", tooBig = false), actions(files, notices)) { photos++ }
        assertEquals(1, files.size)
        assertEquals("image/gif", files[0].second)
        assertArrayEquals(header, files[0].third)
        assertEquals("not as a flattened photo", 0, photos)
        assertTrue(notices.isEmpty())
    }

    @Test fun aGifThatIsTooBigSaysSoAndSendsNothing() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        // Too big, and not a real GIF that could be shrunk: nothing is sent and the size is told.
        deliverPicture(PictureToSend(header, "image/gif", tooBig = true), actions(files, notices)) { error("no photo") }
        assertTrue(files.isEmpty())
        assertEquals(listOf(gifTooBigMessage(header.size.toLong())), notices)
    }

    @Test fun aPictureThatCannotBeReadSaysSoAndSendsNothing() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        deliverPicture(null, actions(files, notices)) { error("no photo") }
        assertTrue(files.isEmpty())
        assertEquals(listOf(PictureNotReadMessage), notices)
    }

    @Test fun theGifLimitIsTheSameAsAPhotos() {
        assertEquals(250_000, SmallPhotoMaxBytes)
    }

    // ---- stickers

    private fun png(colourType: Int, withTrns: Boolean = false): ByteArray {
        val head = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 8, 0, 0, 0, 8, 8, colourType.toByte(), 0, 0, 0)
        return head + (if (withTrns) "tRNS".toByteArray() else ByteArray(0)) + ByteArray(20)
    }
    private fun webp(chunk: String, flags: Int = 0, vp8lByte: Int = 0): ByteArray {
        val b = ByteArray(40)
        "RIFF".toByteArray().copyInto(b, 0); "WEBP".toByteArray().copyInto(b, 8); chunk.toByteArray().copyInto(b, 12)
        if (chunk == "VP8X") b[20] = flags.toByte()
        if (chunk == "VP8L") { b[20] = 0x2F; b[24] = vp8lByte.toByte() }
        return b
    }
    private fun sticker(name: String = "sticker.webp", mime: String = "image/webp") = AttachmentRef("s1", 3, name, mime, 5_000, state = 3)

    @Test fun aStickerIsRecognisedByItsNameAndTypeAndNotConfusedWithAPhotoOrFile() {
        assertTrue(sticker().isSticker)
        assertTrue(sticker("Sticker.png", "image/png").isSticker)
        assertFalse("a photo", AttachmentRef("p", 1, "sticker.webp", "image/webp", 1).isSticker)
        assertFalse("a PNG file with another name", sticker("holiday.png", "image/png").isSticker)
        assertFalse("a GIF", sticker("sticker.gif", "image/gif").isSticker)
        assertFalse("a sticker is not a GIF", sticker().isGif)
    }

    @Test fun aStickerIsPreviewedAsStickerEverywhere() {
        assertEquals("Sticker", previewLine(ChatMessage(false, "sticker.webp", attachment = sticker())))
        assertEquals("Sticker", attachmentLabel(3, "image/webp", "sticker.webp"))
        assertEquals("File", attachmentLabel(3, "image/webp", "photo.webp"))
    }

    @Test fun transparencyAndAnimationAreReadFromTheHeader() {
        assertTrue(hasTransparency(png(6))); assertTrue(hasTransparency(png(4))); assertTrue(hasTransparency(png(3, withTrns = true)))
        assertFalse(hasTransparency(png(2))); assertFalse(hasTransparency(png(3)))
        assertTrue(hasTransparency(webp("VP8X", flags = 0x10))); assertFalse(hasTransparency(webp("VP8X", flags = 0)))
        assertTrue(hasTransparency(webp("VP8L", vp8lByte = 0x10))); assertFalse(hasTransparency(webp("VP8L")))
        assertFalse(hasTransparency(webp("VP8 ")))
        assertTrue(isAnimatedWebp(webp("VP8X", flags = 0x02))); assertFalse(isAnimatedWebp(webp("VP8X", flags = 0x10)))
        assertFalse(hasTransparency(ByteArray(50)))
    }

    @Test fun onlyTransparentOrAnimatedWebpAndPngAreStickers() {
        assertEquals("image/png" to "sticker.png", stickerFormat(png(6)))
        assertEquals("image/webp" to "sticker.webp", stickerFormat(webp("VP8X", flags = 0x10)))
        assertEquals("an animated one without transparency", "image/webp" to "sticker.webp", stickerFormat(webp("VP8X", flags = 0x02)))
        assertNull("an ordinary opaque PNG is a photo", stickerFormat(png(2)))
        assertNull("an opaque WebP is a photo", stickerFormat(webp("VP8 ")))
        assertNull(stickerFormat(header))
    }

    @Test fun aStickerFromTheKeyboardIsSentWholeAsASticker() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        val bytes = webp("VP8X", flags = 0x12)
        deliverPicture(PictureToSend(bytes, "image/webp", tooBig = false), actions(files, notices), fromKeyboard = true) { error("a sticker is not a photo") }
        assertEquals(1, files.size)
        assertEquals("sticker.webp", files[0].first); assertEquals("image/webp", files[0].second)
        assertArrayEquals("unchanged, so the animation and transparency survive", bytes, files[0].third)
        assertTrue(files[0].let { AttachmentRef("x", 3, it.first, it.second, 1).isSticker })
    }

    @Test fun aTransparentPictureFromTheGalleryIsAPhotoNotASticker() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        deliverPicture(PictureToSend(png(6), "image/png", tooBig = false), actions(files, notices), fromKeyboard = false) { }
        assertTrue("never sent as a sticker file", files.isEmpty())
    }

    @Test fun anAnimatedStickerOverTheLimitSaysSoAndSendsNothing() = runBlocking {
        val files = mutableListOf<Triple<String, String, ByteArray>>(); val notices = mutableListOf<String>()
        val big = webp("VP8X", flags = 0x12) + ByteArray(SmallPhotoMaxBytes)
        deliverPicture(PictureToSend(big, "image/webp", tooBig = false), actions(files, notices), fromKeyboard = true) { error("no photo") }
        assertTrue(files.isEmpty())
        assertEquals(listOf(StickerTooBigMessage), notices)
    }
}
