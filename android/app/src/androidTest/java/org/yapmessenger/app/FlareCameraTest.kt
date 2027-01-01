package org.yapmessenger.app

import android.Manifest
import android.content.pm.PackageManager
import android.hardware.camera2.CameraManager
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The capture screen against whatever camera the device has (on an emulator, its pretend one). Skipped where there is none. It shows
 * that a photo and a clip come out and can be made into finished flares; it says nothing about how good a real camera's pictures are.
 */
@RunWith(AndroidJUnit4::class)
class FlareCameraTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private var taken: FlareDraft? = null

    @Before fun ready() {
        assumeTrue("no camera", (context.getSystemService(CameraManager::class.java)).cameraIdList.isNotEmpty())
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        automation.grantRuntimePermission(context.packageName, Manifest.permission.CAMERA)
        automation.grantRuntimePermission(context.packageName, Manifest.permission.RECORD_AUDIO)
        assertEquals(PackageManager.PERMISSION_GRANTED, context.checkSelfPermission(Manifest.permission.CAMERA))
        FlareFiles.clear(context)
    }

    private fun open() {
        compose.setContent { YapTheme { FlareCaptureScreen(ClipVideo.Avc, { taken = it }, {}) } }
        compose.waitUntil(15_000) { runCatching { compose.onNodeWithTag("flare-shutter").assertIsEnabled() }.isSuccess }
    }

    @Test fun aPhotoIsTakenAsAFullStillAndMadeIntoAFlare() {
        open()
        compose.onNodeWithTag("flare-shutter").performClick()
        compose.waitUntil(15_000) { taken != null }
        val draft = taken!!
        val original = FlareImage.upright(draft.file.readBytes())!!
        // A still is a JPEG from the camera; the fallback preview frame would be a PNG.
        assertEquals("a real still, not a preview frame", 0xFF.toByte(), draft.file.readBytes()[0])
        android.util.Log.i("FlareTest", "still ${original.width}x${original.height}, ${draft.file.length()} bytes")
        assertNull(FlareOutgoing.make(draft, "From the camera", 0.5f, emptyList()))
        assertTrue(FlareImage.isSimpleWebp(FlareOutgoing.file(draft).readBytes()))
    }

    @Test fun afterLeavingYapTheCameraOpensAgainAndStillTakesAPhoto() {
        open()
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        Thread.sleep(3_000)
        compose.activityRule.scenario.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        compose.waitUntil(15_000) { runCatching { compose.onNodeWithTag("flare-shutter").assertIsEnabled() }.isSuccess }
        compose.onNodeWithTag("flare-shutter").performClick()
        compose.waitUntil(15_000) { taken != null }
        assertEquals("a real still from the reopened camera", 0xFF.toByte(), taken!!.file.readBytes()[0])
    }

    @Test fun aClipIsRecordedAsAMasterAndMadeIntoAFlare() {
        open()
        compose.onNodeWithTag("flare-shutter").performTouchInput { down(center) }
        compose.mainClock.advanceTimeBy(1_000)
        // The camera is set up again for the clip's picture shape, then records for as long as the finger stays.
        Thread.sleep(5_000)
        compose.onNodeWithTag("flare-shutter").performTouchInput { up() }
        compose.waitUntil(15_000) { taken != null }
        val draft = taken!!
        assertEquals(FlareKind.Clip, draft.kind)
        val out = FlareFiles.newFile(context, "out.mp4")
        val result = FlareClipEncoder.encode(draft.file, out, "From the camera", 0.5f, listOf(ClipVideo.Avc))
        android.util.Log.i("FlareTest", "master ${draft.file.length()} bytes, $result")
        assertTrue(result.bytes in 1..256_000L)
        assertTrue(maxOf(result.width, result.height) <= 854 && minOf(result.width, result.height) <= 480)
    }
}
