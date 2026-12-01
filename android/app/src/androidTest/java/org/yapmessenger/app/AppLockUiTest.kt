package org.yapmessenger.app

import androidx.biometric.BiometricManager
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The App lock switch and the lock screen, shown on their own (the check itself is the phone's). */
@RunWith(AndroidJUnit4::class)
class AppLockUiTest {
    @get:Rule val compose = createComposeRule()

    private fun page(unavailable: String?, onSwitch: (Boolean) -> Unit = {}, enabled: Boolean = false) {
        compose.setContent {
            YapTheme {
                var on by remember { mutableStateOf(enabled) }
                PreferenceScreen("App lock", preview = false, reduceMotion = false, onReduceMotion = {}, back = {}, network = {},
                    appLockEnabled = on, appLockUnavailable = unavailable, onAppLock = { on = it; onSwitch(it) })
            }
        }
    }

    @Test fun theSwitchIsOffByDefaultAndTurnsOn() {
        var asked: Boolean? = null
        page(null, onSwitch = { asked = it })
        compose.onNodeWithContentDescription("App lock").assertIsEnabled().assertIsOff()
        compose.onNodeWithText(AppLockExplanation).assertIsDisplayed()
        compose.onNodeWithContentDescription("App lock").performClick()
        assertEquals(true, asked)
    }

    @Test fun withoutAScreenLockTheSwitchIsGreyedOutAndSaysWhy() {
        val why = lockUnavailableReason(BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED)!!
        page(why)
        compose.onNodeWithContentDescription("App lock").assertIsNotEnabled()
        compose.onNodeWithText(why).assertIsDisplayed()
    }

    @Test fun reasonsAreGivenOnlyWhenTheLockCannotBeUsed() {
        assertNull(lockUnavailableReason(BiometricManager.BIOMETRIC_SUCCESS))
        assertNotNull(lockUnavailableReason(BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE))
        assertNotNull(lockUnavailableReason(BiometricManager.BIOMETRIC_ERROR_HW_UNAVAILABLE))
    }

    @Test fun theLockScreenShowsTheLogoAndAnUnlockButtonAndNothingElse() {
        var unlocked = 0
        compose.setContent { YapTheme { LockScreen("Try again", unlock = { unlocked++ }) } }
        compose.onNodeWithContentDescription("Yap").assertIsDisplayed()
        compose.onNodeWithText("Try again").assertIsDisplayed()
        compose.onNodeWithText("Unlock").assertIsDisplayed().performClick()
        assertEquals(1, unlocked)
    }
}
