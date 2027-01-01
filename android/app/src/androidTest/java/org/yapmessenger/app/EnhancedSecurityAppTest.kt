package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith

/** The running app: the master switch reaches the real settings, and "Hide me now" stores Flare as off. */
@RunWith(AndroidJUnit4::class)
class EnhancedSecurityAppTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val seed = object : ExternalResource() {
        override fun before() {
            context.getSharedPreferences("yap_profile", 0).edit().putBoolean("onboarded", true).putString("name", "Test").commit()
            listOf("flare-settings", "enhanced-security").forEach { context.getSharedPreferences(it, 0).edit().clear().commit() }
            NotificationSettings.setShowText(context, false)
        }
    }
    private val compose = createAndroidComposeRule<MainActivity>()
    @get:Rule val rules: TestRule = RuleChain.outerRule(seed).around(compose)

    private fun waitFor(matcher: SemanticsMatcher) = compose.waitUntil(20_000) { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }

    @Test fun theMasterSwitchAndHideMeNowWorkInTheApp() {
        waitFor(hasContentDescription("Settings"))
        compose.onNodeWithContentDescription("Settings").performClick()
        waitFor(hasText("Enhanced security"))
        compose.onNodeWithText("Enhanced security").performScrollTo().performClick()
        waitFor(hasTestTag("security-master"))
        compose.onNodeWithTag("security-master").performClick()
        compose.waitUntil(20_000) { FlarePrefs.enhanced(context) }
        // The emulator has no screen lock, so app lock is not counted.
        compose.waitUntil(20_000) { runCatching { compose.onNodeWithTag("security-master").assertIsOn() }.isSuccess }
        compose.onNodeWithTag("security-hide-names").assertIsOn()
        compose.onNodeWithTag("security-tor").assertIsOn()
        compose.onNodeWithTag("security-master").performClick()
        compose.waitUntil(20_000) { !FlarePrefs.enhanced(context) }
        compose.waitUntil(20_000) { runCatching { compose.onNodeWithTag("security-hide-names").assertIsOff() }.isSuccess }
        compose.onNodeWithTag("security-tor").assertIsOff()
        assertTrue("the person's Flare choice is not changed", FlarePrefs.wanted(context))

        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        waitFor(hasContentDescription("Settings"))
        compose.onNodeWithContentDescription("Settings").performClick()
        waitFor(hasText("On or off, and Hide me now"))
        compose.onNodeWithText("On or off, and Hide me now").performScrollTo().performClick()
        waitFor(hasTestTag("flare-notice-ok"))
        compose.onNodeWithTag("flare-notice-ok").performClick()
        compose.onNodeWithTag("flare-hide-me").performClick()
        compose.onNodeWithTag("flare-hide-me-yes").performClick()
        compose.waitUntil(20_000) { !FlarePrefs.wanted(context) }
        // The endpoint has cancelled and deleted the friends side.
        compose.waitUntil(20_000) { !FlarePrefs.wipePending(context) }
        compose.onNodeWithTag("flare-switch").assertIsOff()
    }
}
