package org.yapmessenger.app

import android.graphics.BitmapFactory
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** The picture drawn from an avatar is a real 512 pixel JPEG that fits the photo limit. */
@RunWith(AndroidJUnit4::class)
class StylePictureRenderTest {
    private fun decode(jpeg: ByteArray) = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)

    @Test fun everyStyleMakesASquareJpegWithinTheLimit() {
        for (avatar in listOf<AvatarSpec?>(null) + SampleAvatars) {
            val jpeg = renderAvatarStyleJpeg("Ada Lovelace", 0, avatar)
            assertTrue("avatar $avatar is too big", jpeg.size <= SmallPhotoMaxBytes)
            val bitmap = decode(jpeg)
            assertNotNull(bitmap)
            assertEquals(StylePictureSize, bitmap.width)
            assertEquals(StylePictureSize, bitmap.height)
        }
    }

    @Test fun theColourAndTheStyleChangeThePicture() {
        val lime = decode(renderAvatarStyleJpeg("Ada", 0, null))
        val coral = decode(renderAvatarStyleJpeg("Ada", 2, null))
        assertNotEquals(lime.getPixel(20, 20), coral.getPixel(20, 20))
        // A made avatar paints the clothes along the bottom in a different colour from the plain corner.
        val head = decode(renderAvatarStyleJpeg("Ada", 0, AvatarSpec()))
        assertNotEquals(head.getPixel(StylePictureSize / 2, StylePictureSize * 9 / 10), head.getPixel(20, 20))
    }
}
