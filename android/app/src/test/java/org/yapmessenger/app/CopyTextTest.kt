package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CopyTextTest {
    @Test fun aTextMessageCopiesItsText() = assertEquals("hello", messageCopyText(ChatMessage(true, "hello")))

    @Test fun aPhotoWithoutACaptionHasNothingToCopy() {
        val photo = AttachmentRef("a", 1, "photo.jpg", "image/jpeg", 1, state = 3)
        assertNull(messageCopyText(ChatMessage(false, "", attachment = photo)))
        assertNull(messageCopyText(ChatMessage(false, "photo.jpg", attachment = photo)))
    }

    @Test fun aPhotoWithACaptionCopiesTheCaption() {
        val photo = AttachmentRef("a", 1, "photo.jpg", "image/jpeg", 1, state = 3)
        assertEquals("Look at this", messageCopyText(ChatMessage(false, "Look at this", attachment = photo)))
    }
}
