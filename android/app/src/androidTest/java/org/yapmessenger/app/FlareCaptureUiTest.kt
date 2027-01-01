package org.yapmessenger.app

import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The camera screen with a camera, permissions and a clock stood in: taps, holds and what each leaves behind. No real camera. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class FlareCaptureUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private var now = 10_000L
    private var taken: FlareDraft? = null
    private var cancelled = false

    private class FakeDevice(private val clock: () -> Long) : FlareCaptureDevice {
        override var ready by mutableStateOf(true)
        override val aspect = 9f / 16f
        override val canSwitch = true
        override var problem by mutableStateOf("")
        var stops = 0
        var starts = 0
        var retries = 0
        override fun stop() { stops++; dropClip() }
        override fun start() { starts++ }
        override fun retry() { retries++; problem = ""; ready = true }
        var switches = 0
        var drops = 0
        var recording = false
        var withAudio: Boolean? = null
        var limit: () -> Unit = {}
        @Composable override fun Preview(modifier: Modifier) { Box(modifier.background(Color.DarkGray).testTag("fake-preview")) }
        override fun switch() { switches++ }
        override fun takePhoto(done: (FlareDraft?, String?) -> Unit) = done(FlareDraft.fromCamera(FlareKind.Photo, File("photo"), clock()), null)
        override fun startClip(withAudio: Boolean, started: () -> Unit, limit: () -> Unit, failed: (String) -> Unit) {
            this.withAudio = withAudio; recording = true; this.limit = limit; started()
        }
        override fun stopClip(): FlareDraft { recording = false; return FlareDraft.fromCamera(FlareKind.Clip, File("clip"), clock()) }
        override fun dropClip() { if (recording) drops++; recording = false }
        override fun close() { dropClip() }
    }

    private class FakePermissions : FlareCapturePermissions {
        override var camera by mutableStateOf(true)
        override var cameraNeedsSettings by mutableStateOf(false)
        override var microphone = true
        override var microphoneUndecided by mutableStateOf(false)
        var cameraRequests = 0
        var settingsOpened = 0
        var microphoneRequests = 0
        override fun requestCamera() { cameraRequests++ }
        override fun openSettings() { settingsOpened++ }
        override fun requestMicrophone() { microphoneRequests++; microphoneUndecided = false }
        override fun refresh() {}
    }

    private val device = FakeDevice { now }
    private val permissions = FakePermissions()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private var posting by mutableStateOf<FlareDraft?>(null)

    @Before fun noFlaresTakenYet() = FlarePrefs.setFlaresTaken(context, 0)

    /** The camera, or the post screen once [posting] is set, on the real screen or one of a forced [size]. */
    private fun show(video: ClipVideo? = ClipVideo.Avc, scale: Float = 1f, size: DpSize? = null) = compose.setContent {
        val screen = @Composable {
            val base = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(base.density, scale)) {
                YapTheme {
                    val draft = posting
                    if (draft == null) FlareCaptureScreen(video, { taken = it }, { cancelled = true }, permissions, device) { now }
                    else FlarePostScreen(draft, { _, _, _, _ -> }, {}, elapsed = { 0L })
                }
            }
        }
        if (size == null) screen() else DeviceConfigurationOverride(DeviceConfigurationOverride.ForcedSize(size)) { screen() }
    }

    private val tall = DpSize(360.dp, 900.dp)
    private val sixteenByNine = DpSize(360.dp, 640.dp)

    private val shutter get() = compose.onNodeWithTag("flare-shutter")
    private fun holdDown() { shutter.performTouchInput { down(center) }; compose.mainClock.advanceTimeBy(1_000); compose.waitForIdle() }
    private fun lift() { shutter.performTouchInput { up() }; compose.waitForIdle() }
    /** Moves the injected clock on and lets the screen redraw. */
    private fun record(ms: Long) { now += ms; compose.mainClock.advanceTimeBy(100); compose.waitForIdle() }
    private fun ring() = compose.onNodeWithTag("flare-ring", useUnmergedTree = true).fetchSemanticsNode().config[SemanticsProperties.ProgressBarRangeInfo].current
    private fun actions() = shutter.fetchSemanticsNode().config[SemanticsActions.CustomActions]
    private fun act(label: String) { val action = actions().single { it.label == label }; compose.runOnUiThread { action.action() }; compose.waitForIdle() }

    @Test fun aTapTakesAPhoto() {
        show()
        compose.onNodeWithText("Tap for a photo, hold for a clip").assertIsDisplayed()
        shutter.performClick()
        compose.waitForIdle()
        assertEquals(FlareKind.Photo, taken!!.kind)
    }

    @Test fun aHoldRecordsAClipWithTheRingAndNoSwitchButton() {
        show()
        compose.onNodeWithTag("flare-switch-camera").assertIsDisplayed()
        holdDown()
        assertTrue(device.recording)
        compose.onNodeWithTag("flare-switch-camera").assertDoesNotExist()
        record(7_500)
        assertEquals(0.5f, ring(), 0.04f)
        compose.onNodeWithText("of 15 s", substring = true).assertDoesNotExist()
        assertEquals("Recording, 15 seconds at most", shutter.fetchSemanticsNode().config[SemanticsProperties.StateDescription])
        assertNull(taken)
        lift()
        assertEquals(FlareKind.Clip, taken!!.kind)
    }

    @Test fun slidingOffTheButtonDoesNotStopTheClip() {
        show()
        holdDown()
        shutter.performTouchInput { moveTo(center.copy(x = center.x + 600f, y = center.y - 900f)) }
        record(3_000)
        assertTrue(device.recording)
        lift()
        assertEquals(FlareKind.Clip, taken!!.kind)
    }

    @Test fun liftingTooSoonDropsTheClipAndSaysSo() {
        show()
        holdDown()
        record(300)
        lift()
        assertNull(taken)
        assertEquals(1, device.drops)
        compose.onNodeWithText("Hold for longer to record a clip.").assertIsDisplayed()
    }

    @Test fun theLimitKeepsTheClipOnce() {
        show()
        holdDown()
        record(15_000)
        compose.runOnUiThread { device.limit() }
        val first = taken
        assertNotNull(first)
        lift()
        assertSame(first, taken)
        assertEquals(0, device.drops)
    }

    @Test fun aCancelledGestureAndBackBothStopAndDelete() {
        show()
        holdDown()
        record(3_000)
        shutter.performTouchInput { cancel() }
        compose.waitForIdle()
        assertEquals(1, device.drops)
        holdDown()
        record(3_000)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertEquals(2, device.drops)
        assertTrue(cancelled)
        assertNull(taken)
    }

    @Test fun leavingYapStopsAndDeletes() {
        show()
        holdDown()
        record(3_000)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        assertEquals(1, device.drops)
        assertNull(taken)
    }

    @Test fun theFirstHoldAsksAboutTheMicrophoneAndRecordsNothing() {
        permissions.microphone = false
        permissions.microphoneUndecided = true
        show()
        holdDown()
        lift()
        assertEquals(1, permissions.microphoneRequests)
        assertFalse(device.recording)
        assertNull(taken)
        holdDown()
        assertEquals("refused: a clip without sound", false, device.withAudio)
        record(2_000)
        lift()
        assertEquals(FlareKind.Clip, taken!!.kind)
    }

    @Test fun withNoEncoderHoldingDoesNothing() {
        show(video = null)
        compose.onNodeWithText("Tap for a photo").assertIsDisplayed()
        assertEquals(listOf("Take a photo"), actions().map { it.label })
        holdDown()
        lift()
        assertFalse(device.recording)
        assertNull(taken)
    }

    @Test fun aScreenReaderCanStartAndStopAClip() {
        show()
        act("Start a clip")
        assertTrue(device.recording)
        record(4_000)
        assertEquals(listOf("Stop the clip"), actions().map { it.label })
        act("Stop the clip")
        assertEquals(FlareKind.Clip, taken!!.kind)
    }

    @Test fun theEnterKeyTakesAPhoto() {
        show()
        shutter.requestFocus()
        shutter.performKeyInput { pressKey(Key.Enter) }
        compose.waitForIdle()
        assertEquals(FlareKind.Photo, taken!!.kind)
    }

    @Test fun aCameraThatCannotStartSaysWhyAndCanBeTriedAgain() {
        show()
        compose.runOnUiThread { device.ready = false; device.problem = "The camera could not start." }
        compose.onNodeWithTag("flare-capture-error").assertTextEquals("The camera could not start.")
        compose.onNodeWithTag("flare-shutter").assertIsNotEnabled()
        compose.onNodeWithTag("flare-camera-retry").performClick()
        assertEquals(1, device.retries)
        compose.onNodeWithTag("flare-capture-error").assertDoesNotExist()
        compose.onNodeWithTag("flare-camera-retry").assertDoesNotExist()
        compose.onNodeWithTag("flare-shutter").assertIsEnabled()
    }

    @Test fun theCameraIsLetGoOutOfSightButNotForAQuestionOnTop() {
        show()
        compose.waitForIdle()
        val starts = device.starts
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.STARTED)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        compose.waitForIdle()
        assertEquals("a pause keeps the preview", 0, device.stops)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        assertEquals(1, device.stops)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        compose.waitForIdle()
        assertEquals(starts + 1, device.starts)
    }

    @Test fun switchingCamerasAsksTheDevice() {
        show()
        compose.onNodeWithContentDescription("Switch camera").performClick()
        assertEquals(1, device.switches)
    }

    @Test fun withNoCameraPermissionThereIsAWayToAllowIt() {
        permissions.camera = false
        show()
        compose.onNodeWithText("Yap needs the camera").assertIsDisplayed()
        compose.onNodeWithTag("flare-shutter").assertDoesNotExist()
        compose.onNodeWithTag("flare-allow-camera").performClick()
        assertEquals("asked on opening and again by the button", 2, permissions.cameraRequests)
        compose.runOnUiThread { permissions.cameraNeedsSettings = true }
        compose.onNodeWithText("Open settings").performClick()
        assertEquals(1, permissions.settingsOpened)
    }

    private fun bounds(tag: String) = compose.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot

    @Test fun thePictureIsAsWideAsTheScreenAllowsAndStartsAtTheTop() {
        show()
        val screen = bounds("flare-capture")
        val picture = bounds("fake-preview")
        assertEquals(9f / 16f, picture.width / picture.height, 0.01f)
        val close = compose.onNodeWithContentDescription("Close the camera").fetchSemanticsNode().boundsInRoot
        assertTrue("the close button floats on it", picture.top <= close.top && close.bottom <= picture.bottom)
        // Either as wide as the screen, or fitted by height with the hint just under it.
        if (picture.width < screen.width - 2) assertTrue(bounds("flare-capture-hint").top - picture.bottom < picture.height * 0.05f)
    }

    private fun assertWhollyOnThePicture(vararg tags: String) {
        val picture = bounds("fake-preview")
        for (tag in tags) {
            val button = bounds(tag)
            assertTrue("$tag $button on $picture", button.left >= picture.left && button.right <= picture.right && button.top >= picture.top && button.bottom <= picture.bottom)
            compose.onNodeWithTag(tag).assertIsDisplayed()
        }
    }

    @Test fun onATallScreenTheControlsAreUnderTheFullWidthPicture() {
        show(size = tall)
        val picture = bounds("fake-preview")
        assertEquals(bounds("flare-capture").width, picture.width, 2f)
        assertTrue(bounds("flare-shutter").top >= picture.bottom)
        assertTrue(bounds("flare-switch-camera").top >= picture.bottom)
        assertTrue(bounds("flare-capture-hint").top >= bounds("flare-shutter").bottom)
        assertEquals(bounds("flare-capture").center.x, bounds("flare-shutter").center.x, 2f)
        shutter.assertIsDisplayed()
        compose.onNodeWithTag("flare-capture-hint").assertIsDisplayed()
    }

    @Test fun onASixteenByNineScreenTheControlsAreWhollyOnThePicture() {
        show(size = sixteenByNine)
        assertWhollyOnThePicture("flare-shutter", "flare-switch-camera")
        compose.onNodeWithTag("flare-capture-hint").assertIsDisplayed()
    }

    private fun nothingMovesWhileRecording(size: DpSize) {
        show(size = size)
        val shutterAt = bounds("flare-shutter")
        val pictureAt = bounds("fake-preview")
        holdDown()
        record(3_000)
        assertEquals(shutterAt, bounds("flare-shutter"))
        assertEquals(pictureAt, bounds("fake-preview"))
        lift()
    }

    @Test fun nothingMovesWhileRecordingOnATallScreen() = nothingMovesWhileRecording(tall)

    @Test fun nothingMovesWhileRecordingOnASixteenByNineScreen() = nothingMovesWhileRecording(sixteenByNine)

    private fun theHintStopsAfterTwoFlares(size: DpSize) {
        show(size = size)
        val shutterAt = bounds("flare-shutter")
        val pictureAt = bounds("fake-preview")
        shutter.performClick()
        compose.onNodeWithTag("flare-capture-hint").assertIsDisplayed()
        holdDown()
        record(3_000)
        lift()
        compose.onNodeWithTag("flare-capture-hint").assertDoesNotExist()
        assertEquals(shutterAt, bounds("flare-shutter"))
        assertEquals(pictureAt, bounds("fake-preview"))
        assertEquals("remembered on this phone", FlareHintTakes, FlarePrefs.flaresTaken(context))
        shutter.assertContentDescriptionEquals("Take a photo, or hold to record a clip")
    }

    @Test fun theHintStopsAfterTwoFlaresAndNothingMovesOnATallScreen() = theHintStopsAfterTwoFlares(tall)

    @Test fun theHintStopsAfterTwoFlaresAndNothingMovesOnASixteenByNineScreen() = theHintStopsAfterTwoFlares(sixteenByNine)

    private fun thePostScreenKeepsThePicture(size: DpSize, strip: Boolean) {
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(2)) }
        show(size = size)
        val shutterAt = bounds("flare-shutter").center
        val pictureAt = bounds("fake-preview")
        compose.runOnUiThread { posting = FlareDraft.fromCamera(FlareKind.Photo, file, 0) }
        compose.waitForIdle()
        val posted = bounds("flare-preview")
        assertEquals(pictureAt.left, posted.left, 2f)
        assertEquals(pictureAt.top, posted.top, 2f)
        assertEquals(pictureAt.width, posted.width, 2f)
        if (strip) {
            assertEquals(shutterAt.x, bounds("flare-send").center.x, 2f)
            assertEquals(shutterAt.y, bounds("flare-send").center.y, 2f)
        }
    }

    @Test fun thePostScreenPutsSendWhereTheShutterWas() = thePostScreenKeepsThePicture(tall, strip = true)

    @Test fun thePostScreenKeepsThePictureOnASixteenByNineScreen() = thePostScreenKeepsThePicture(sixteenByNine, strip = false)

    @Test fun onASmallScreenWithLargeTextTheButtonsStayWhollyOnThePicture() {
        show(scale = 2f, size = DpSize(320.dp, 640.dp))
        assertWhollyOnThePicture("flare-shutter", "flare-switch-camera")
        compose.onNodeWithTag("flare-capture-hint").assertIsDisplayed()
        compose.onNodeWithContentDescription("Close the camera").assertIsDisplayed()
    }

    @Test fun whereTheHintDoesNotFitTheStripItIsLeftOutAndTheControlsStay() {
        show(scale = 2f, size = DpSize(320.dp, 760.dp))
        assertTrue(bounds("flare-shutter").top >= bounds("fake-preview").bottom)
        shutter.assertIsDisplayed()
        compose.onNodeWithTag("flare-switch-camera").assertIsDisplayed()
        compose.onNodeWithTag("flare-capture-hint").assertIsNotDisplayed()
    }
}
