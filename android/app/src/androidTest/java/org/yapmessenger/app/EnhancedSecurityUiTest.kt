package org.yapmessenger.app

import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The Enhanced security page's master switch and Flare row, and "Hide me now" on the Flare tab. Nothing is sent or received. */
@RunWith(AndroidJUnit4::class)
class EnhancedSecurityUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private var appLock by mutableStateOf(false)
    private var names by mutableStateOf(false)
    private var showText by mutableStateOf(true)
    private var tor by mutableStateOf(false)
    private var flareOff by mutableStateOf(false)
    private var held = false
    private val memory = EnhancedSecurityMemory.inMemory()

    @Before fun fresh() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().apply()
    }

    private fun page(unavailable: String? = null, refuseLock: Boolean = false) {
        compose.setContent { YapTheme {
            EnhancedSecurityContent(
                appLockEnabled = appLock, appLockUnavailable = unavailable, onAppLock = { if (!it || !refuseLock) appLock = it },
                hideNames = names, onHideNames = { names = it }, showText = showText, onShowText = { showText = it },
                options = InternetOptions(JustYap.id, false, tor, {}, { tor = it }), locked = false, openIdentity = {}, back = {},
                flareOff = flareOff, onFlareOff = { flareOff = it }, flaresHeld = { held }, memory = memory
            )
        } }
    }

    private fun all() = listOf(appLock, names, !showText, tor, flareOff)
    private fun master() = compose.onNodeWithTag("security-master")
    private fun row(tag: String) = compose.onNodeWithTag(tag).performScrollTo()

    @Test fun theMasterTurnsEverythingOnAndOffRestoresWhatWasThere() {
        names = true
        page()
        compose.onNodeWithText("1 of 5 protections on", substring = true).assertIsDisplayed()
        master().assertIsOff().performClick()
        compose.waitForIdle()
        assertEquals(List(5) { true }, all())
        master().assertIsOn()
        compose.onNodeWithTag("security-confirm").assertDoesNotExist()
        master().performClick()
        compose.waitForIdle()
        assertEquals(listOf(false, true, false, false, false), all())
        master().assertIsOff()
    }

    @Test fun aRowChangedByHandKeepsItsValueAndTheMasterFollows() {
        page()
        master().performClick()
        row("security-tor").performClick()
        compose.waitForIdle()
        assertFalse(tor)
        row("security-master").assertIsOff()
        compose.onNodeWithText("4 of 5 protections on", substring = true).assertExists()
        row("security-tor").performClick()
        row("security-master").assertIsOn().performClick()
        compose.waitForIdle()
        assertEquals(listOf(false, false, false, true, false), all())
    }

    @Test fun anUnavailableAppLockIsNotCountedAndThePageSaysSo() {
        page(unavailable = "Set up a screen lock first.")
        master().performClick()
        compose.waitForIdle()
        master().assertIsOn()
        assertFalse(appLock)
        compose.onNodeWithText("4 of 4 protections on", substring = true).assertIsDisplayed()
        compose.onNodeWithTag("security-notes").assertTextContains("App lock is not available on this phone", substring = true)
    }

    @Test fun aRefusedAppLockLeavesTheRestOnAndSaysSo() {
        page(refuseLock = true)
        master().performClick()
        compose.waitForIdle()
        master().assertIsOff()
        assertEquals(listOf(false, true, true, true, true), all())
        compose.onNodeWithTag("security-notes").assertTextContains("App lock did not turn on.")
    }

    @Test fun flaresOnThePhoneAreOnlyDeletedAfterAgreeing() {
        held = true
        page()
        row("security-flare-off").performClick()
        compose.onNodeWithTag("security-confirm").assertIsDisplayed()
        compose.onNodeWithTag("security-confirm-no").performClick()
        compose.waitForIdle()
        assertFalse(flareOff)
        row("security-master").performClick()
        compose.onNodeWithTag("security-confirm-no").performClick()
        compose.waitForIdle()
        assertEquals("cancelled: nothing changed", listOf(false, false, false, false, false), all())
        row("security-flare-off").performClick()
        compose.onNodeWithTag("security-confirm-yes").performClick()
        compose.waitForIdle()
        assertTrue(flareOff)
        // Turning it off deletes nothing, so there is nothing to ask.
        row("security-flare-off").performClick()
        compose.onNodeWithTag("security-confirm").assertDoesNotExist()
        assertFalse(flareOff)
    }

    private fun session() = FlareSession(enhancedSecurity = { flareOff }).apply { clipVideo = ClipVideo.Avc }

    @Test fun hideMeNowAsksFirstAndThenRuns() {
        FlarePrefs.setNoticeSeen(context)
        var hidden = 0
        val s = session(); s.switchOn(true)
        compose.setContent { YapTheme { FlareScreen(s, true, { true }, back = {}, openChat = {}, hideMeNow = { hidden++; s.hideMeNow() }) } }
        compose.onNodeWithTag("flare-hide-me").assertIsDisplayed().performClick()
        compose.onNodeWithTag("flare-hide-me-no").performClick()
        assertEquals(0, hidden)
        compose.onNodeWithTag("flare-hide-me").performClick()
        compose.onNodeWithTag("flare-hide-me-yes").performClick()
        compose.waitForIdle()
        assertEquals(1, hidden)
        assertFalse(s.on)
        compose.onNodeWithTag("flare-switch").assertIsOff()
        compose.onNodeWithTag("flare-message").assertIsDisplayed()
    }

    @Test fun theFlareTabLeadsToEnhancedSecurityWhileItHasFlareOff() {
        FlarePrefs.setNoticeSeen(context)
        flareOff = true
        var opened = false
        compose.setContent { YapTheme { FlareScreen(session(), true, { true }, back = {}, openChat = {}, openSecurity = { opened = true }) } }
        compose.onNodeWithTag("flare-switch").assertIsNotEnabled()
        compose.onNodeWithTag("flare-hide-me").assertDoesNotExist()
        compose.onNodeWithTag("flare-open-security").performClick()
        assertTrue(opened)
    }

    // ---- Pictures of the pages, written to the app's files for a person to look at.

    private fun picture(name: String) {
        compose.waitForIdle()
        val folder = File(context.filesDir, "pictures").apply { mkdirs() }
        File(folder, "$name.png").outputStream().use { compose.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test fun picturesOfThePage() {
        showText = false
        page()
        picture("enhanced-security-off")
        master().performClick()
        picture("enhanced-security-on")
    }

    @Test fun pictureOfTheFlareTab() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        compose.setContent { YapTheme { FlareScreen(s, true, { true }, back = {}, openChat = {}, hideMeNow = {}) } }
        picture("flare-tab")
    }
}
