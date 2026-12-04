package org.yapmessenger.app

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertContentDescriptionContains
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith

/** The avatar maker, opened from Settings the way a person reaches it. */
@RunWith(AndroidJUnit4::class)
class AvatarMakerUiTest {
    private val prefs get() = InstrumentationRegistry.getInstrumentation().targetContext.getSharedPreferences("yap_profile", 0)

    private val seedProfile = object : ExternalResource() {
        override fun before() {
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            listOf("BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "BLUETOOTH_ADVERTISE", "NEARBY_WIFI_DEVICES", "POST_NOTIFICATIONS", "ACCESS_FINE_LOCATION")
                .forEach { runCatching { instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, "android.permission.$it") } }
            // Initials, no stored avatar, so each test starts from the same place.
            prefs.edit().putBoolean("onboarded", true).putString("name", "Test").putString("avatar_spec", "").putBoolean("reduce_motion", true).commit()
        }
    }
    private val compose = createAndroidComposeRule<MainActivity>()
    @get:Rule val rules: TestRule = RuleChain.outerRule(seedProfile).around(compose)

    private val changeAvatar = SemanticsMatcher("clickable labelled Change avatar") {
        it.config.getOrNull(SemanticsActions.OnClick)?.label == "Change avatar"
    }

    private fun openMaker() {
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Tap to edit profile").performClick()
        compose.onNode(changeAvatar).performClick()
        compose.onNodeWithText("Make your avatar").performClick()
        compose.onNodeWithTag("avatar-preview").assertIsDisplayed()
    }

    /** Tabs further right are off screen until the row scrolls to them. */
    private fun tab(name: String) {
        compose.onNodeWithTag("avatar-tabs").performScrollToNode(hasText(name))
        compose.onNodeWithText(name).performClick()
    }

    /** Options further down the grid are off screen until it scrolls to them. */
    private fun pick(option: String) {
        compose.onNodeWithTag("avatar-options").performScrollToNode(hasContentDescription(option))
        compose.onNodeWithContentDescription(option).performClick()
    }

    private fun previewDescription() = compose.onNodeWithTag("avatar-preview").fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty()

    @Test fun makerOpensOnTheFaceTabAndDoneIsFullyOnScreen() {
        openMaker()
        // Face options are showing, not hair ones.
        compose.onNodeWithContentDescription("Face: Round").assertIsDisplayed()
        compose.onNodeWithText("Use initials instead").assertIsDisplayed()
        compose.onNodeWithTag("avatar-done").assertIsDisplayed()
        val done = compose.onNodeWithTag("avatar-done").getUnclippedBoundsInRoot()
        val root = compose.onAllNodes(isRoot()).onFirst().getUnclippedBoundsInRoot()
        val view = compose.activity.window.decorView
        val bar = androidx.core.view.ViewCompat.getRootWindowInsets(view)
            ?.getInsets(androidx.core.view.WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0
        val barDp = with(androidx.compose.ui.unit.Density(view.context)) { bar.toDp() }
        assertTrue("Done bottom ${done.bottom} is above ${root.bottom} minus the navigation bar $barDp", done.bottom <= root.bottom - barDp)
    }

    @Test fun makerOpensFromSettingsAndAnOptionChangesThePreview() {
        openMaker()
        tab("Hair")
        pick("Hair: Quiff")
        val before = previewDescription()
        pick("Hair: Fade")
        compose.onNodeWithTag("avatar-preview").assertContentDescriptionContains("Fade", substring = true)
        assertNotEquals(before, previewDescription())
        // Another chip shows another set of options.
        tab("Glasses")
        pick("Glasses: Sunglasses")
        compose.onNodeWithTag("avatar-preview").assertContentDescriptionContains("Sunglasses", substring = true)
    }

    @Test fun doneSavesTheAvatar() {
        openMaker()
        tab("Hair")
        pick("Hair: Quiff")
        compose.onNodeWithTag("avatar-done").performClick()
        compose.waitForIdle()
        val saved = AvatarSpec.decode(prefs.getString("avatar_spec", ""))
        assertTrue("an avatar was stored", saved != null)
        assertEquals(12, saved!!.hair)
    }

    @Test fun closeThrowsTheChangesAway() {
        openMaker()
        tab("Hair")
        pick("Hair: Quiff")
        compose.onNodeWithContentDescription("Close").performClick()
        compose.waitForIdle()
        assertEquals("", prefs.getString("avatar_spec", ""))
    }

    @Test fun useInitialsGoesBackToInitials() {
        openMaker()
        tab("Hair")
        pick("Hair: Quiff")
        compose.onNodeWithText("Use initials instead").performClick()
        compose.waitForIdle()
        assertEquals("", prefs.getString("avatar_spec", ""))
    }
}
