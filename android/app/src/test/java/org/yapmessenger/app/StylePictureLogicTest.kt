package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** When the picture drawn from the avatar style is sent to friends. */
class StylePictureLogicTest {
    private val key = avatarStyleKey("Ada Lovelace", 2, 0)
    private val nothing = SentPicture(present = false, fromStyle = false, styleKey = "")

    @Test fun aStyleAndNoPhotoSendsThePicture() {
        assertTrue(shouldSendStylePicture(nothing, key))
    }

    @Test fun aRealPhotoWinsOverTheStyle() {
        assertFalse(shouldSendStylePicture(SentPicture(present = true, fromStyle = false, styleKey = ""), key))
        // Even if an old style key were still remembered.
        assertFalse(shouldSendStylePicture(SentPicture(present = true, fromStyle = false, styleKey = key), key))
    }

    @Test fun removingThePhotoGoesBackToTheStylePicture() {
        val photoRemoved = SentPicture(present = false, fromStyle = false, styleKey = "")
        assertTrue(shouldSendStylePicture(photoRemoved, key))
    }

    @Test fun theSameStyleIsNotSentTwice() {
        assertFalse(shouldSendStylePicture(SentPicture(present = true, fromStyle = true, styleKey = key), key))
    }

    @Test fun aChangedStyleIsSentAgain() {
        val sent = SentPicture(present = true, fromStyle = true, styleKey = key)
        assertTrue(shouldSendStylePicture(sent, avatarStyleKey("Ada Lovelace", 3, 0)))
        assertTrue(shouldSendStylePicture(sent, avatarStyleKey("Ada Lovelace", 2, 4)))
    }

    @Test fun aMissingStoredPictureIsSentAgainEvenIfFlaggedAsStyle() {
        assertTrue(shouldSendStylePicture(SentPicture(present = false, fromStyle = true, styleKey = key), key))
    }

    @Test fun theNameMattersOnlyWhenTheStyleShowsInitials() {
        assertNotEquals(avatarStyleKey("Ada Lovelace", 1, 0), avatarStyleKey("Grace Hopper", 1, 0))
        assertEquals(avatarStyleKey("Ada Lovelace", 1, 0), avatarStyleKey("  ada   lovelace ", 1, 0))
        assertEquals(avatarStyleKey("Ada", 1, 4), avatarStyleKey("Grace", 1, 4))
    }
}
