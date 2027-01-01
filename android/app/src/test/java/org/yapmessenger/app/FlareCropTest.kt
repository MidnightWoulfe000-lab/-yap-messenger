package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Test

/** The sums behind "what is shown is what is saved", and where a caption goes. */
class FlareCropTest {
    /** How much of [width] by [height], from its middle, the preview shows in a space of shape [aspect]. */
    private fun shown(width: Float, height: Float, aspect: Float): Pair<Float, Float> {
        val (childWidth, childHeight) = FlareImage.cover(900f, 900f / aspect, width / height)
        return 900f / childWidth to 900f / aspect / childHeight
    }

    private fun saved(width: Int, height: Int): Pair<Float, Float> =
        FlareImage.kept(width, height).let { it.first.toFloat() / width to it.second.toFloat() / height }

    @Test fun thePreviewShowsWhatIsSavedForEveryWayTheSensorSitsOnBothCameras() {
        for (sensor in listOf(0, 90, 180, 270)) for (front in listOf(false, true)) for ((width, height) in listOf(1920 to 1440, 2592 to 1944, 1920 to 1080)) {
            val turned = FlareCamera.orientation(sensor, 0, front) % 180 != 0
            val upright = if (turned) height to width else width to height
            val aspect = if (upright.first > upright.second) 16f / 9f else 9f / 16f
            val preview = shown(upright.first.toFloat(), upright.second.toFloat(), aspect)
            val picture = saved(upright.first, upright.second)
            val case = "sensor $sensor, front $front, ${width}x$height"
            // Both are the middle of the picture, so the front preview's mirroring changes nothing about which part it is.
            assertEquals(case, picture.first, preview.first, 0.002f)
            assertEquals(case, picture.second, preview.second, 0.002f)
            val kept = FlareImage.kept(upright.first, upright.second)
            assertEquals(case, aspect, kept.first.toFloat() / kept.second, 0.002f)
            if (turned) assertEquals("a phone's picture is 9:16: $case", 9f / 16f, kept.first.toFloat() / kept.second, 0.002f)
        }
    }

    /** A preview and a still of different shapes are different middles of the sensor, yet must be trimmed to the same part of it. */
    @Test fun aWidePreviewAndAFourByThreeStillCoverTheSameSensor() {
        fun onSensor(width: Int, height: Int): Pair<Float, Float> {
            // Upright, as a phone's sensor is turned: the sensor is 3 wide by 4 high.
            val stream = width.toFloat() / height
            val (sensorWide, sensorHigh) = if (stream > 0.75f) 1f to 0.75f / stream else stream / 0.75f to 1f
            val (across, down) = saved(width, height)
            return sensorWide * across to sensorHigh * down
        }
        val preview = onSensor(1080, 1920)
        val still = onSensor(1944, 2592)
        assertEquals(still.first, preview.first, 0.002f)
        assertEquals(still.second, preview.second, 0.002f)
    }

    @Test fun thePictureIsTrimmedAtItsSidesAndNeverStretched() {
        assertEquals(1458 to 2592, FlareImage.kept(1944, 2592))
        assertEquals(720 to 1280, FlareImage.kept(960, 1280))
        assertEquals("already the shape", 720 to 1280, FlareImage.kept(720, 1280))
        assertEquals("narrower than 9:16 is trimmed top and bottom", 900 to 1600, FlareImage.kept(900, 2000))
        assertEquals("sideways", 1280 to 720, FlareImage.kept(1280, 960))
        assertEquals(1280 to 720, FlareImage.kept(1280, 720))
    }

    @Test fun theCaptionsPlaceRunsFromTheTopToTheBottom() {
        assertEquals(0f, FlareCaptions.top(1000f, 100f, 0f))
        assertEquals(450f, FlareCaptions.top(1000f, 100f, 0.5f))
        assertEquals(900f, FlareCaptions.top(1000f, 100f, 1f))
        assertEquals(900f, FlareCaptions.top(1000f, 100f, 7f))
        assertEquals("a band taller than the picture", 0f, FlareCaptions.top(50f, 100f, 1f))
    }

    @Test fun theCaptionIsLiftedOnlyAsFarAsTheKeyboardNeeds() {
        assertEquals("clear of the keyboard", 0f, FlareCaptions.lift(top = 100f, band = 100f, pictureTop = 50f, keyboardTop = 800f))
        assertEquals("just above it", 350f, FlareCaptions.lift(top = 900f, band = 100f, pictureTop = 50f, keyboardTop = 700f))
        assertEquals("never above the picture", 20f, FlareCaptions.lift(top = 20f, band = 100f, pictureTop = 50f, keyboardTop = 60f))
    }
}
