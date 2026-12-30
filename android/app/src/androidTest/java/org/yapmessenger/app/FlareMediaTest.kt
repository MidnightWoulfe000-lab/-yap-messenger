package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.media.ExifInterface
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.ByteArrayOutputStream
import java.io.File

/** Runs on a phone or emulator, because it needs Android's own image encoder and EXIF reader. */
@RunWith(AndroidJUnit4::class)
class FlareMediaTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    /** A real JPEG that carries a GPS position, a camera make, a date and a rotation. */
    private fun jpegWithLocation(): ByteArray {
        val bitmap = Bitmap.createBitmap(800, 400, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(40, 90, 200)) }
        val file = File(context.cacheDir, "flare-test-${System.nanoTime()}.jpg")
        file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it) }
        ExifInterface(file.absolutePath).apply {
            setAttribute(ExifInterface.TAG_GPS_LATITUDE, "51/1,30/1,0/1"); setAttribute(ExifInterface.TAG_GPS_LATITUDE_REF, "N")
            setAttribute(ExifInterface.TAG_GPS_LONGITUDE, "0/1,7/1,0/1"); setAttribute(ExifInterface.TAG_GPS_LONGITUDE_REF, "W")
            setAttribute(ExifInterface.TAG_MAKE, "TestMake"); setAttribute(ExifInterface.TAG_DATETIME, "2026:12:20 10:00:00")
            setAttribute(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_ROTATE_90.toString())
            saveAttributes()
        }
        return file.readBytes().also { file.delete() }
    }

    private fun hasGps(bytes: ByteArray) = runCatching { ExifInterface(bytes.inputStream()).getLatLong(FloatArray(2)) }.getOrDefault(false)

    @Test fun theTestPictureReallyCarriesALocation() {
        val bytes = jpegWithLocation()
        assertTrue(FlareImage.hasMetadata(bytes))
        assertTrue(hasGps(bytes))
    }

    @Test fun reencodingRemovesLocationCameraAndDate() {
        val clean = FlareImage.reencode(jpegWithLocation())!!
        assertFalse("the result still holds an EXIF, XMP or ICC chunk", FlareImage.hasMetadata(clean))
        assertFalse(String(clean, Charsets.ISO_8859_1).contains("TestMake"))
        assertFalse(String(clean, Charsets.ISO_8859_1).contains("2026:12:20"))
        val exif = runCatching { ExifInterface(clean.inputStream()) }.getOrNull()
        assertFalse(hasGps(clean))
        assertNull(exif?.getAttribute(ExifInterface.TAG_MAKE))
    }

    @Test fun theRotationTagIsAppliedBeforeItIsThrownAway() {
        val clean = FlareImage.reencode(jpegWithLocation())!!
        val decoded = BitmapFactory.decodeByteArray(clean, 0, clean.size)
        assertTrue("an 800x400 picture marked as rotated 90 degrees comes out tall", decoded.height > decoded.width)
    }

    @Test fun photosAreShrunkToTheFlareSize() {
        val big = Bitmap.createBitmap(3000, 2000, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.GRAY) }
        val bytes = FlareImage.encode(big)
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        assertEquals(FlareProfile.Standard.photoLongEdge, maxOf(decoded.width, decoded.height))
        assertFalse(FlareImage.hasMetadata(bytes))
    }

    @Test fun somethingThatIsNotAPictureIsRefused() {
        assertNull(FlareImage.reencode(byteArrayOf(1, 2, 3)))
    }

    @Test fun theEncoderListIsReadFromThePhone() {
        // Whatever this phone has, the choice is HEVC, H.264 or null (photos only), never anything else.
        assertTrue(FlareEncoders.choose() in listOf(ClipVideo.Hevc, ClipVideo.Avc, null))
    }

    private fun pixel(bytes: ByteArray, xFraction: Float, yFraction: Float): Int {
        val b = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        return b.getPixel((b.width * xFraction).toInt(), (b.height * yFraction).toInt())
    }
    private fun brightness(c: Int) = Color.red(c) + Color.green(c) + Color.blue(c)

    @Test fun aCaptionIsDrawnIntoTheEncodedPhoto() {
        val plain = FlareImage.encode(Bitmap.createBitmap(720, 960, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(230, 230, 120)) })
        val captioned = FlareCaptions.burnIn(plain, "Best act of the night", 0.5f)!!
        assertFalse(FlareImage.hasMetadata(captioned))
        // The middle of the picture sits in the translucent band, so it is much darker than the untouched top.
        assertTrue(brightness(pixel(captioned, 0.02f, 0.5f)) < brightness(pixel(plain, 0.02f, 0.5f)) - 150)
        assertTrue(Math.abs(brightness(pixel(captioned, 0.02f, 0.03f)) - brightness(pixel(plain, 0.02f, 0.03f))) < 30)
        // White text pixels exist inside the band.
        val b = BitmapFactory.decodeByteArray(captioned, 0, captioned.size)
        var white = 0
        for (x in 0 until b.width step 3) for (y in (b.height * 0.42f).toInt() until (b.height * 0.58f).toInt() step 3) if (brightness(b.getPixel(x, y)) > 600) white++
        assertTrue("no caption text found in the band", white > 20)
    }

    @Test fun theCaptionBandFollowsItsPosition() {
        val plain = FlareImage.encode(Bitmap.createBitmap(720, 960, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.rgb(230, 230, 120)) })
        val top = FlareCaptions.burnIn(plain, "Hello", 0f)!!
        val bottom = FlareCaptions.burnIn(plain, "Hello", 1f)!!
        assertTrue(brightness(pixel(top, 0.02f, 0.02f)) < 300 && brightness(pixel(top, 0.02f, 0.97f)) > 500)
        assertTrue(brightness(pixel(bottom, 0.02f, 0.97f)) < 300 && brightness(pixel(bottom, 0.02f, 0.02f)) > 500)
    }

    @Test fun anOverLongCaptionIsRefusedAndNothingIsDrawn() {
        val plain = FlareImage.encode(Bitmap.createBitmap(200, 200, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.GRAY) })
        assertNull(FlareCaptions.burnIn(plain, "x".repeat(81), 0.5f))
        assertNull(FlareCaptions.burnIn(plain, "   ", 0.5f))
    }
}
