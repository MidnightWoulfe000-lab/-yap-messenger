package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class MessageDetailsUiTest {
    private val secure by lazy { SecureModel(androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as android.app.Application) }
    // An already-onboarded profile, so YapApp opens on the Chats screen.
    private val profile by lazy {
        val context = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.applicationContext
        context.getSharedPreferences("yap_profile", 0).edit().putBoolean("onboarded", true).putString("name", "Test").commit()
        ProfileStore(context)
    }
    @get:Rule val compose = createComposeRule()

    @Test fun previewCannotSend() {
        compose.setContent { YapTheme { YapApp(secure = secure, discoverMesh = {}, scan = {}, share = {}, profile = profile) } }
        compose.onNodeWithContentDescription("Your profile").performClick()
        compose.onNodeWithText("Settings").performClick()
        compose.onNodeWithText("Preview the full design").performScrollTo().performClick()
        compose.onNodeWithText("Ravi").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Send").assertIsNotEnabled()
    }

    @Test fun networkKeepsYourPhoneCentred() {
        compose.setContent { YapTheme { YapApp(secure = secure, discoverMesh = {}, scan = {}, share = {}, profile = profile) } }
        compose.onNodeWithText("Mesh activity").performClick()
        fun checkCentre() {
            val map = compose.onNodeWithTag("network-map").fetchSemanticsNode().boundsInRoot
            val phone = compose.onNodeWithTag("network-self").fetchSemanticsNode().boundsInRoot
            assertTrue("Phone must stay horizontally centred", kotlin.math.abs(map.center.x - phone.center.x) <= 1f)
            assertTrue("Phone must stay vertically centred", kotlin.math.abs(map.center.y - phone.center.y) <= 1f)
        }
        checkCentre()
    }

    // A real group shows its real member count under its name, and never the design preview's sample text.
    @Test fun aRealGroupHeaderShowsItsRealMemberCountNotSampleText() {
        compose.setContent {
            YapTheme {
                ConversationScreen(ChatSummary("group:g1", "Group", "", group = true), emptyList(), false, "", {}, false, "", {},
                    {}, {}, {}, {}, secure = true, groupMembers = 3)
            }
        }
        compose.onNodeWithText("3 members · End-to-end encrypted").assertIsDisplayed()
        compose.onNodeWithText("Sample", substring = true).assertDoesNotExist()
        compose.onNodeWithText("6 members", substring = true).assertDoesNotExist()
    }

    // A group message shows only its own real state: queued until a carrier takes it, never "Delivered".
    @Test fun aQueuedGroupMessageJourneyNeverClaimsDelivery() {
        compose.setContent { YapTheme { MessageDetailsScreen(ChatMessage(true, "hi", "", 1, 1_760_000_000_000L, group = true), false, back = {}) } }
        compose.onNodeWithText("Waiting for a connection").assertExists()
        compose.onNodeWithText("No delivery receipts in groups").assertExists()
        compose.onNodeWithText("Delivered", substring = true).assertDoesNotExist()
        compose.onNodeWithText("confirmed receipt", substring = true).assertDoesNotExist()
        compose.onNodeWithText("paired key", substring = true).assertDoesNotExist()
    }

    @Test fun aHandedOnGroupMessageStillNeverClaimsDelivery() {
        compose.setContent {
            YapTheme { MessageDetailsScreen(ChatMessage(true, "hi", "", 1, 1_760_000_000_000L, acknowledgedAt = 1_760_000_005_000L, group = true), false, back = {}) }
        }
        compose.onNodeWithText("Handed to mesh or relay").assertExists()
        compose.onNodeWithText("No delivery receipts in groups").assertExists()
        compose.onNodeWithText("Delivered", substring = true).assertDoesNotExist()
    }

    // A message you sent shows no route, and the old "does not record" note is gone.
    @Test fun aSentMessageJourneyClaimsNoRoute() {
        compose.setContent { YapTheme { MessageDetailsScreen(ChatMessage(true, "hi", "", 1, 1_760_000_000_000L, acknowledgedAt = 1_760_000_005_000L, secure = true), false, back = {}) } }
        compose.onNodeWithText("Route not known for messages you send").assertExists()
        compose.onNodeWithText("Direct", substring = true).assertDoesNotExist()
        compose.onNodeWithText("Passed on by", substring = true).assertDoesNotExist()
        compose.onNodeWithText("doesn't yet record", substring = true).assertDoesNotExist()
    }

    @Test fun aReceivedMessageJourneyShowsOnlyTheHopCountAsReported() {
        compose.setContent { YapTheme { MessageDetailsScreen(ChatMessage(false, "hi", "", 2, 1_760_000_000_000L, secure = true, hopsLeft = 6), false, back = {}) } }
        compose.onNodeWithText("Passed on by 2 phones · as the envelope reports, not proven").assertExists()
        compose.onNodeWithText("doesn't yet record", substring = true).assertDoesNotExist()
    }

    @Test fun aDirectReceivedMessageSaysDirect() {
        compose.setContent { YapTheme { MessageDetailsScreen(ChatMessage(false, "hi", "", 3, 1_760_000_000_000L, group = true, hopsLeft = 8), false, back = {}) } }
        compose.onNodeWithText("Direct · as the envelope reports, not proven").assertExists()
    }
}
