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
        compose.onNodeWithText("No delivery receipts in groups.").assertExists()
        assertTrue(compose.onAllNodesWithText("Sent").fetchSemanticsNodes().isEmpty())
        compose.onNodeWithText("Delivered", substring = true).assertDoesNotExist()
        compose.onNodeWithText("confirmed receipt", substring = true).assertDoesNotExist()
        compose.onNodeWithText("paired key", substring = true).assertDoesNotExist()
    }

    @Test fun aHandedOnGroupMessageStillNeverClaimsDelivery() {
        compose.setContent {
            YapTheme { MessageDetailsScreen(ChatMessage(true, "hi", "", 1, 1_760_000_000_000L, acknowledgedAt = 1_760_000_005_000L, group = true), false, back = {}) }
        }
        assertTrue("a taken group message is Sent", compose.onAllNodesWithText("Sent").fetchSemanticsNodes().isNotEmpty())
        compose.onNodeWithText("Waiting for a connection").assertDoesNotExist()
        compose.onNodeWithText("No delivery receipts in groups.").assertExists()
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

    private fun conversation(messages: List<ChatMessage>, images: Map<String, androidx.compose.ui.graphics.ImageBitmap> = emptyMap(), details: (Long) -> Unit = {}) {
        compose.setContent {
            YapTheme {
                ConversationScreen(ChatSummary("group:g1", "Group", "", group = true), messages, false, "", {}, false, "", {},
                    {}, {}, {}, details, secure = true, images = images, groupMembers = 3)
            }
        }
    }

    // A group message a carrier took shows one "Sent" tick; one still on this phone shows the waiting clock.
    @Test fun aGroupMessageIsSentOnceACarrierTookIt() {
        conversation(listOf(
            ChatMessage(true, "queued one", "", 1, 1_760_000_000_000L, group = true),
            ChatMessage(true, "taken one", "", 2, 1_760_000_001_000L, acknowledgedAt = 1_760_000_005_000L, group = true)))
        compose.onNodeWithContentDescription("Waiting to send").assertExists()
        compose.onNodeWithContentDescription("Sent").assertExists()
        compose.onNodeWithContentDescription("Delivered").assertDoesNotExist()
    }

    @Test fun longPressOffersCopyAndMessageDetails() {
        var opened = -1L
        conversation(listOf(ChatMessage(false, "hello there", "", 7, 1_760_000_000_000L, group = true)), details = { opened = it })
        compose.onNodeWithText("hello there").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Copy").assertIsDisplayed()
        compose.onNodeWithContentDescription("Message details").assertIsDisplayed()
        compose.onNodeWithContentDescription("Message details").performClick()
        compose.runOnIdle { assertEquals(7L, opened) }
    }

    // A plain tap on a text message does nothing: details are only in the long-press menu (owner, 1 December 2026).
    @Test fun tappingATextMessageOpensNothing() {
        var opened = -1L
        conversation(listOf(ChatMessage(false, "just a tap", "", 8, 1_760_000_000_000L, group = true)), details = { opened = it })
        compose.onNodeWithText("just a tap").performClick()
        compose.onNodeWithContentDescription("Copy").assertDoesNotExist()
        compose.runOnIdle { assertEquals(-1L, opened) }
    }

    @Test fun copyPutsTheTextOnTheClipboard() {
        conversation(listOf(ChatMessage(true, "copy me", "", 1, 1_760_000_000_000L, group = true)))
        compose.onNodeWithText("copy me").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Copy").performClick()
        compose.runOnIdle {
            val clip = (androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext
                .getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager).primaryClip
            assertEquals("copy me", clip?.getItemAt(0)?.text?.toString())
        }
    }

    @Test fun aPhotoWithoutACaptionOffersNoCopy() {
        val photo = AttachmentRef("a1", 1, "photo.jpg", "image/jpeg", 10, state = 3)
        val bitmap = androidx.compose.ui.graphics.ImageBitmap(40, 30)
        conversation(listOf(ChatMessage(false, "", "", 1, 1_760_000_000_000L, attachment = photo)), mapOf("a1" to bitmap))
        compose.onNodeWithContentDescription("Photo").performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Copy").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Message details").assertIsDisplayed()
    }

    @Test fun tappingAPhotoOpensItFullScreenAndCloseReturns() {
        val photo = AttachmentRef("a1", 1, "photo.jpg", "image/jpeg", 10, state = 3)
        val bitmap = androidx.compose.ui.graphics.ImageBitmap(40, 30)
        conversation(listOf(ChatMessage(false, "", "", 1, 1_760_000_000_000L, attachment = photo)), mapOf("a1" to bitmap))
        compose.onNodeWithTag("photo-viewer").assertDoesNotExist()
        compose.onNodeWithContentDescription("Photo").performClick()
        compose.onNodeWithTag("photo-viewer").assertExists()
        compose.onNodeWithContentDescription("Close photo").performClick()
        compose.onNodeWithTag("photo-viewer").assertDoesNotExist()
    }
}
