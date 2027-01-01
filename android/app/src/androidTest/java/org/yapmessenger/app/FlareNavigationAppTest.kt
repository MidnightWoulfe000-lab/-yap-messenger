package org.yapmessenger.app

import android.app.Application
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith

/** The running app: holding "Your flare" and the Settings row both reach the Flare page, and Back returns to where each started. */
@RunWith(AndroidJUnit4::class)
class FlareNavigationAppTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val seed = object : ExternalResource() {
        override fun before() {
            context.getSharedPreferences("yap_profile", 0).edit().putBoolean("onboarded", true).putString("name", "Test").commit()
            context.getSharedPreferences("flare-settings", 0).edit().clear().putBoolean("notice_seen", true).commit()
        }
    }
    private val compose = createAndroidComposeRule<MainActivity>()
    @get:Rule val rules: TestRule = RuleChain.outerRule(seed).around(compose)
    private val model get() = SecureModel.get(context.applicationContext as Application)

    @After fun nearbyOff() = InstrumentationRegistry.getInstrumentation().runOnMainSync { model.disableMesh() }

    private fun waitFor(matcher: SemanticsMatcher) = compose.waitUntil(30_000) { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
    private fun back() = compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }

    @Test fun longPressAndSettingsBothReachTheFlarePage() {
        waitFor(hasContentDescription("Settings"))
        compose.waitUntil(30_000) { !model.locked }
        // The row is there only while Flare is on, and Flare needs nearby messaging.
        // The session outlives a test in this process, so an earlier test may have left Flare off whatever the stored choice says.
        compose.runOnUiThread { model.enableMesh(); FlareRuntime.session(context).switchOn(true) }
        waitFor(hasTestTag("flare-story-own"))
        compose.onNodeWithTag("flare-story-own").performTouchInput { longClick() }
        waitFor(hasTestTag("flare-switch"))
        back()
        waitFor(hasTestTag("flare-story-own"))

        compose.onNodeWithContentDescription("Settings").performClick()
        waitFor(hasText("On or off, and Hide me now"))
        compose.onNodeWithText("On or off, and Hide me now").performScrollTo().performClick()
        waitFor(hasTestTag("flare-switch"))
        // Turned off here, it can be turned on again from here.
        compose.onNodeWithTag("flare-switch").performClick()
        compose.onNodeWithTag("flare-switch").assertIsOff()
        back()
        waitFor(hasText("On or off, and Hide me now"))
        back()
        waitFor(hasContentDescription("Settings"))
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
        context.getSharedPreferences("flare-settings", 0).edit().clear().commit()
    }
}
