package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Profile backup: the Backup page, the restore question, the moved lock, and the pending-restore store on a real Keystore. */
@RunWith(AndroidJUnit4::class)
class BackupUiTest {
    @get:Rule val compose = createComposeRule()

    private class Recording(private val start: BackupMode = BackupMode.Off) : BackupControls {
        var strictCode: String? = null
        var easyOn = false
        override val mode get() = start
        override val easyOffered = true
        override val lastHanded = 0L
        override val lastWritten = 0L
        override val problem = ""
        override val freshPrompt = false
        override fun dismissFreshPrompt() {}
        override fun requireLock(title: String, then: () -> Unit) = then()
        override fun newCode(done: (String?) -> Unit) = done("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-JJJJ-KKKK-MMMM-NNNN-PPPP-QQQQ-RRRR-SSSS")
        override fun checkCode(code: String, done: (String?) -> Unit) = done(null)
        override fun turnOnEasy(done: (String?) -> Unit) { easyOn = true; done(null) }
        override fun turnOnStrict(code: String, done: (String?) -> Unit) { strictCode = code; done(null) }
        override fun turnOff(done: (String?) -> Unit) = done(null)
        override fun backUpNow(done: (String?) -> Unit) = done(null)
    }

    @Test fun offShowsTheThreeChoicesAndEasyExplainsItself() {
        val controls = Recording()
        compose.setContent { YapTheme { BackupPage(controls, back = {}) } }
        compose.onNodeWithText("Off").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Strict").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Easy").performScrollTo().performClick()
        compose.onNodeWithText("Turn on Easy").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Android decides when and whether a backup runs", substring = true).performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Turn on Easy").performScrollTo().performClick()
        assertTrue(controls.easyOn)
    }

    @Test fun strictShowsTheCodeOnceAndNeedsTwoGroupsBack() {
        val controls = Recording()
        compose.setContent { YapTheme { BackupPage(controls, back = {}) } }
        compose.onNodeWithText("Strict").performScrollTo().performClick()
        compose.onNodeWithText("Your recovery code".uppercase()).assertExists()
        compose.onNodeWithText("I have saved it").performScrollTo().performClick()
        compose.onNodeWithText("Turn on Strict").performScrollTo().assertIsNotEnabled()
        compose.onNodeWithText("Check you have it".uppercase()).assertExists()
        assertNull(controls.strictCode)
    }

    @Test fun theRestoreQuestionOffersWhatWasFoundAndStartingFresh() {
        var fresh = false
        compose.setContent {
            YapTheme {
                RestoreScreen(RestoreOffer(BackupPreview(3, 2, System.currentTimeMillis() - 60_000, 5), strictFile = false), working = false, error = "",
                    inspectStrict = { _, done -> done(null, BackupWrongCode) }, checkCode = { _, done -> done(null) },
                    restoreEasy = {}, restoreStrict = {}, startFresh = { fresh = true })
            }
        }
        compose.onNodeWithText("Restore this Yap?").assertIsDisplayed()
        compose.onNodeWithText("3 friends", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Waiting to reconnect", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Start fresh instead").performClick()
        assertTrue(fresh)
    }

    @Test fun aWrongCodeAndADamagedFileGiveTheSameSingleAnswer() {
        compose.setContent {
            YapTheme {
                RestoreScreen(RestoreOffer(null, strictFile = true), working = false, error = "",
                    inspectStrict = { _, done -> done(null, BackupWrongCode) }, checkCode = { _, done -> done(null) },
                    restoreEasy = {}, restoreStrict = {}, startFresh = {})
            }
        }
        compose.onNodeWithText("XXXX-XXXX-XXXX-\u2026").performScrollTo().performClick()
        compose.onNode(hasSetTextAction()).performTextInput("ABCD")
        compose.onNodeWithText("Open the backup").performScrollTo().performClick()
        compose.onNodeWithText(BackupWrongCode).assertExists()
    }

    @Test fun theMovedPhoneSaysSoPlainlyAndOffersErase() {
        compose.setContent { YapTheme { MovedScreen() } }
        compose.onNodeWithText(BackupWords.MOVED_TITLE).assertIsDisplayed()
        compose.onNodeWithText("Erase this phone's Yap data").performClick()
        compose.onNodeWithText("Erase Yap data on this phone?").assertIsDisplayed()
        compose.onNodeWithText("Cancel").performClick()
    }

    @Test fun thePendingRestoreIsWrappedByTheKeystoreKeptThenDeleted() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        var now = 1_000L
        val pending = PendingRestore(context) { now }
        pending.delete()
        assertNull(pending.load())
        val body = ByteArray(4096) { (it % 251).toByte() }
        pending.save(body)
        assertTrue(pending.exists())
        assertArrayEquals(body, pending.load())
        // Not readable as stored.
        val stored = java.io.File(context.noBackupFilesDir, "backup-pending/easy-restore.bin").readBytes()
        assertFalse(stored.toList().windowed(16).any { it == body.toList().take(16) })
        now += PendingRestore.LIFE_MS + 1
        assertNull(pending.load())
        assertFalse(pending.exists())
    }

    @Test fun theStartUpSweepRemovesAReadableCopyOnRealStorage() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val files = BackupFiles(context.filesDir)
        files.writeEasy(ByteArray(64) { 5 })
        assertTrue(files.sweep())
        assertEquals(false, files.easy.exists())
    }
}
