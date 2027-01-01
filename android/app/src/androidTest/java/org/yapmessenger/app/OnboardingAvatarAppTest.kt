package org.yapmessenger.app

import android.app.Activity
import android.app.Application
import android.app.Instrumentation
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.view.KeyEvent
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.content.FileProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import java.io.File

/** Choosing an avatar or photo on the first welcome page, in the real app as a new person sees it. */
@RunWith(AndroidJUnit4::class)
class OnboardingAvatarAppTest {
    private val instrumentation get() = InstrumentationRegistry.getInstrumentation()
    private val context get() = instrumentation.targetContext
    private val prefs get() = context.getSharedPreferences("yap_profile", 0)

    private val newPerson = object : ExternalResource() {
        override fun before() {
            // Finishing the welcome screens stores a picture drawn from the avatar, and it stays in the database between tests.
            // Without this flag the next test would take it for a photo the new person had chosen.
            prefs.edit().clear().putBoolean("reduce_motion", true).putBoolean("photo_from_style", true).commit()
        }
        override fun after() {
            prefs.edit().clear().commit()
        }
    }
    private val compose = createAndroidComposeRule<MainActivity>()
    @get:Rule val rules: TestRule = RuleChain.outerRule(newPerson).around(compose)

    private val pencil = SemanticsMatcher("clickable labelled Change avatar") {
        it.config.getOrNull(SemanticsActions.OnClick)?.label == "Change avatar"
    }

    private fun back() {
        instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
        compose.waitForIdle()
    }

    private fun openSheet() {
        compose.onNode(pencil).performClick()
        compose.onNodeWithText("Add a picture").assertIsDisplayed()
    }

    @Test fun anAvatarMadeOnTheFirstPageIsShownAndKept() {
        openSheet()
        compose.onNodeWithText("Make your avatar").assertIsDisplayed().performClick()
        compose.onNodeWithTag("avatar-preview").assertIsDisplayed()
        compose.onNodeWithTag("avatar-done").assertIsDisplayed().performClick()
        compose.onNodeWithText("Add a picture").assertDoesNotExist()
        openSheet()
        compose.onNodeWithText("Change your avatar").assertIsDisplayed()
        compose.onNodeWithText("Done").performClick()
        compose.onNode(hasSetTextAction()).performTextInput("Sam")
        compose.onNodeWithText("Continue").performScrollTo().performClick()
        compose.onNodeWithText("Not now").performScrollTo().performClick()
        compose.waitForIdle()
        assertTrue(prefs.getBoolean("onboarded", false))
        assertNotNull(AvatarSpec.decode(prefs.getString("avatar_spec", null)))
    }

    @Test fun initialsCanBeChosenAfterAnAvatar() {
        openSheet()
        compose.onNodeWithText("Make your avatar").performClick()
        compose.onNodeWithTag("avatar-done").performClick()
        openSheet()
        compose.onNodeWithText("Change your avatar").performClick()
        compose.onNodeWithText("Use initials instead").assertIsDisplayed().performClick()
        openSheet()
        compose.onNodeWithText("Make your avatar").assertIsDisplayed()
    }

    @Test fun backClosesTheMakerThenTheSheetAndLeavesThePage() {
        openSheet()
        compose.onNodeWithText("Make your avatar").performClick()
        compose.onNodeWithTag("avatar-preview").assertIsDisplayed()
        back()
        compose.onNodeWithTag("avatar-preview").assertDoesNotExist()
        compose.onNodeWithText("Add a picture").assertIsDisplayed()
        back()
        compose.onNodeWithText("Add a picture").assertDoesNotExist()
        compose.onNode(pencil).assertIsDisplayed()
        assertFalse(compose.activity.isFinishing)
    }

    @Test fun thePhotoButtonOpensThePickerAndTheChosenPhotoShows() {
        val folder = File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }
        val file = File(folder, "onboarding-photo.jpg")
        file.outputStream().use { Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.JPEG, 90, it) }
        val uri = FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)
        // Android 9 has no photo picker, so the request goes to the document picker there.
        val filter = IntentFilter(Intent.ACTION_OPEN_DOCUMENT).apply { addAction("android.provider.action.PICK_IMAGES"); addDataType("image/*") }
        val picker = instrumentation.addMonitor(filter, Instrumentation.ActivityResult(Activity.RESULT_OK, Intent().setData(uri)), true)
        val model = SecureModel.get(context.applicationContext as Application)
        try {
            openSheet()
            compose.onNodeWithText("Add a picture").performClick()
            compose.waitUntil(15_000) { picker.hits == 1 && model.profileJpeg != null }
            compose.onNodeWithText("Add a picture").assertDoesNotExist()
            compose.onNode(pencil).performClick()
            compose.onNodeWithText("Change picture").assertIsDisplayed()
            compose.onNodeWithText("Remove").performClick()
            compose.waitUntil(15_000) { model.profileJpeg == null }
        } finally {
            instrumentation.removeMonitor(picker)
            file.delete()
        }
    }
}
