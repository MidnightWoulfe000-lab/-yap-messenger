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
        deliverPicture(PictureToSend(header, "image/gif", tooBig = true), actions(files, notices)) { error("no photo") }
        assertTrue(files.isEmpty())
        assertEquals(listOf(GifTooBigMessage), notices)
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
}
