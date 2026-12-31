package org.yapmessenger.app

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
@org.junit.FixMethodOrder(org.junit.runners.MethodSorters.NAME_ASCENDING)
class YapUiTest {
    // Skip first-run onboarding so these tests start on the Chats screen.
    private val seedProfile = object : ExternalResource() {
        override fun before() {
            // Nearby messaging asks for these when a scan starts; granted up front so no system
            // dialog covers the screen while a test scans.
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            listOf("BLUETOOTH_SCAN", "BLUETOOTH_CONNECT", "BLUETOOTH_ADVERTISE", "NEARBY_WIFI_DEVICES", "POST_NOTIFICATIONS", "ACCESS_FINE_LOCATION")
                .forEach { runCatching { instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, "android.permission.$it") } }
            InstrumentationRegistry.getInstrumentation().targetContext.getSharedPreferences("yap_profile", 0)
                .edit().putBoolean("onboarded", true).putString("name", "Test").commit()
        }
    }
    private val compose = createAndroidComposeRule<MainActivity>()
    @get:Rule val rules: TestRule = RuleChain.outerRule(seedProfile).around(compose)

    private fun back() = compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
    private fun preview() {
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Preview the full design").performScrollTo().performClick()
        compose.onNodeWithText("Design preview · Sample data").assertIsDisplayed()
    }

    @Test fun pairingPageLoadsNativeIdentityAndScannableCode() {
        compose.onNodeWithText("Add a friend").performScrollTo().performClick()
        compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("Your Yap pairing code", substring = true).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Your Yap pairing code", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Scan their code").performScrollTo().assertIsEnabled()
        // The add-friend screen no longer shows a fingerprint.
        compose.onNodeWithText("Your fingerprint").assertDoesNotExist()
    }

    @Test fun newChatChooserOffersFriendAndGroups() {
        // The chats list has no group buttons of its own. With friends, the + button opens the chooser;
        // with none, the first-run page offers the same two choices as text links.
        if (compose.onAllNodesWithContentDescription("New chat").fetchSemanticsNodes().isNotEmpty()) {
            compose.onNodeWithContentDescription("New chat").performClick()
            compose.onNodeWithText("Add a friend").assertIsDisplayed()
            compose.onNodeWithText("Join a group").assertIsDisplayed()
            compose.onNodeWithText("New group").performClick()
        } else compose.onNodeWithText("Start a group").performScrollTo().performClick()
        compose.onNodeWithText("Group scramble").assertDoesNotExist()
        compose.onNodeWithText("Group name").performTextInput("Test group")
        compose.onNodeWithText("Create group").performScrollTo().performClick()
        // The engine made the group; the next screen is its own invitation screen, not the friend one.
        compose.waitUntil(20_000) { compose.onAllNodesWithText("Invite to Group").fetchSemanticsNodes().isNotEmpty() }
        compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("Your Yap pairing code", substring = true).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("This code invites the person into this group", substring = true).performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Waiting for them to scan").assertExists()
        back()
        if (compose.onAllNodesWithContentDescription("New chat").fetchSemanticsNodes().isNotEmpty()) {
            compose.onNodeWithContentDescription("New chat").performClick()
            compose.onNodeWithText("Join a group").performClick()
        } else compose.onNodeWithText("Join a group").performScrollTo().performClick()
        // One step at a time: only the scan is offered until an invitation arrives.
        compose.onNodeWithText("Steps").assertDoesNotExist()
        compose.onNodeWithText("Ask to join").assertDoesNotExist()
        compose.onNode(hasText("Scan the group invite") and hasClickAction()).assertIsDisplayed()
        compose.waitUntil(15_000) { runCatching { compose.onNode(hasText("Scan the group invite") and hasClickAction()).assertIsEnabled() }.isSuccess }
        // Without NFC the code is on the page itself, beside the scan button.
        compose.onNodeWithContentDescription("Your Yap pairing code", substring = true).performScrollTo().assertIsDisplayed()
    }

    /** A second phone's code, made by a separate endpoint on this device. */
    private fun otherPhonesCode(): Pair<EndpointRepository, String> {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val other = EndpointRepository(java.io.File(context.noBackupFilesDir, "messaging"), KeystoreDatabaseKeys(context), "ui-other-${java.util.UUID.randomUUID()}")
        other.open(); other.call("offer")
        return other to other.call("view").getJSONObject("view").getJSONObject("offer").getString("qr")
    }

    // Invites to a new group and goes back first: leaving the invitation screen once left this phone's code marked
    // as that invitation, and the scan was then refused.
    // The scan from "Join a group" is a group-join scan: the engine lists a join attempt. (It reserves this
    // phone's code for ten minutes, so it runs last; the plain-scan case is tested in the engine.)
    @Test fun zzScanningFromJoinAGroupMakesAGroupJoinAttempt() {
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as android.app.Application
        val model = SecureModel.get(app)
        val (other, qr) = otherPhonesCode()
        try {
            if (compose.onAllNodesWithContentDescription("New chat").fetchSemanticsNodes().isNotEmpty()) {
                compose.onNodeWithContentDescription("New chat").performClick()
                compose.onNodeWithText("New group").performClick()
            } else compose.onNodeWithText("Start a group").performScrollTo().performClick()
            compose.onNodeWithText("Group name").performTextInput("Invited group")
            compose.onNodeWithText("Create group").performScrollTo().performClick()
            compose.waitUntil(20_000) { compose.onAllNodesWithText("Invite to Group").fetchSemanticsNodes().isNotEmpty() }
            compose.waitUntil(15_000) { compose.onAllNodesWithContentDescription("Your Yap pairing code", substring = true).fetchSemanticsNodes().isNotEmpty() }
            back()
            if (compose.onAllNodesWithContentDescription("New chat").fetchSemanticsNodes().isNotEmpty()) {
                compose.onNodeWithContentDescription("New chat").performClick()
                compose.onNodeWithText("Join a group").performClick()
            } else compose.onNodeWithText("Join a group").performScrollTo().performClick()
            compose.onNode(hasText("Scan the group invite") and hasClickAction()).assertIsDisplayed()
            compose.runOnUiThread { model.scannedQr = qr }
            // Scanning may raise the system's nearby-devices permission dialog, which hides the
            // screen, so the engine's own list is read instead of the screen.
            // (waitUntil also lets the screen's effects run, which Thread.sleep would not.)
            compose.waitUntil(20_000) { model.snapshot.joins.any { !it.inviter } }
            assertEquals(1, model.snapshot.joins.count { !it.inviter })
        } finally { other.close() }
    }

    // Walks back through the preview's sample conversation.
    @Test fun systemBackReturnsThroughControlsAndConversationToChats() {
        preview()
        compose.onNodeWithText("Ravi").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Connection controls").performClick()
        compose.onNodeWithText("Connections").assertIsDisplayed()
        back()
        compose.onNodeWithText("Message…").assertExists()
        back()
        compose.onNodeWithText("All").assertIsDisplayed()
    }

    @Test fun networkAndSettingsRemainReachableAndTruthful() {
        compose.onNodeWithContentDescription("Mesh activity", substring = true).performClick()
        compose.onNodeWithText("Your network").assertIsDisplayed()
        compose.onNodeWithText("Internet · planned").assertDoesNotExist()
        compose.onNodeWithText("Connections, not physical positions").assertDoesNotExist()
        compose.onNodeWithContentDescription("Network details").performClick()
        compose.onNodeWithText("Advanced").performScrollTo().performClick()
        compose.onNodeWithText("Copy mesh log").performScrollTo().assertIsDisplayed()
        // The old internet relay was removed, so there is no address to type.
        compose.onNodeWithText("Relay URL").assertDoesNotExist()
        back() // Advanced to Connections
        back() // Connections to Mesh activity
        back() // Mesh activity to Chats
        compose.onNodeWithContentDescription("Settings").performClick()
        compose.onNodeWithText("Enhanced security").performScrollTo().performClick()
        compose.onNodeWithText("Privacy & identity").performScrollTo().performClick()
        compose.onNodeWithText("Your fingerprint").performScrollTo().assertIsDisplayed()
        back() // Identity to Enhanced security
        back() // Enhanced security to Settings
        back() // Settings to Chats
        compose.onNodeWithText("All").assertIsDisplayed()
    }

    @Test fun previewIncludesGroupAndJourneyScreensWithTransportLegend() {
        preview()
        compose.onNodeWithText("Ravi").performScrollTo().performClick()
        compose.onNodeWithContentDescription("Send").assertIsNotEnabled()
        compose.onNodeWithText("meeting_notes.pdf").performScrollTo().performTouchInput { longClick() }
        compose.onNodeWithContentDescription("Message details").performClick()
        compose.onNodeWithText("Queued").assertIsDisplayed()
        compose.onNodeWithText("Recipient's phone confirmed receipt").performScrollTo().assertIsDisplayed()
        back()
        back()
        compose.onNodeWithText("Maya").performScrollTo().performClick()
        compose.onNodeWithText("Internet").assertIsDisplayed()
        back()
        compose.onNodeWithText("Anfield Crew").performScrollTo().performClick()
        compose.onNodeWithText("Anfield Crew").performClick()
        compose.onNodeWithText("Membership requests").performScrollTo().assertIsDisplayed()
        back()
        back()
        compose.onNodeWithContentDescription("Mesh activity", substring = true).performClick()
        compose.onNodeWithText("3 sample devices").assertIsDisplayed()
        compose.onNodeWithText("Via Ravi · Local mesh").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Exit preview").performClick()
        compose.onNodeWithText("Ravi").assertDoesNotExist()
    }

    // An encrypted chat keeps its draft in the
    // process-wide SecureModel, and the preview's composer is disabled, so a draft cannot be typed in a
    // sample conversation. This checks that the encrypted draft survives the activity being recreated, and
    // that the open screen survives too. (Typing into a real encrypted chat needs a paired contact.)
    @Test fun draftSurvivesActivityRecreation() {
        val secure = SecureModel.get(compose.activity.application)
        compose.runOnUiThread { secure.draft = "Keep my draft" }
        preview()
        compose.onNodeWithText("Ravi").performScrollTo().performClick()
        compose.activityRule.scenario.recreate()
        compose.onNodeWithContentDescription("Connection controls").assertIsDisplayed()
        compose.runOnUiThread { assertEquals("Keep my draft", SecureModel.get(compose.activity.application).draft) }
        compose.runOnUiThread { secure.draft = "" }
    }

    @Test fun backExitsPreviewAtTheChatsRoot() {
        preview()
        back()
        compose.onNodeWithText("Design preview · Sample data").assertDoesNotExist()
    }

    @Test fun searchAndGroupFiltersHaveHonestEmptyStates() {
        compose.onNodeWithText("Groups").performClick()
        compose.onNode(hasScrollAction() and hasAnyDescendant(hasText("No groups yet"))).performScrollToNode(hasText("No groups yet"))
        compose.onNodeWithText("No groups yet").assertIsDisplayed()
        compose.onNodeWithText("All").performClick()
        compose.onNodeWithContentDescription("Search chats").performClick()
        compose.onNode(hasSetTextAction()).performTextInput("missing name")
        compose.onNode(hasScrollAction() and hasAnyDescendant(hasText("No chats found"))).performScrollToNode(hasText("No chats found"))
        compose.onNodeWithText("No chats found").assertIsDisplayed()
    }

    private fun longPress(name: String) = compose.onNodeWithText(name).performTouchInput { longClick() }

    @Test fun longPressSelectsChatsAndBackLeavesSelection() {
        preview()
        longPress("Ravi")
        compose.onNodeWithContentDescription("1 selected").assertExists()
        compose.onNodeWithText("Anfield Crew").performClick()
        compose.onNodeWithContentDescription("2 selected").assertExists()
        // The sample preview never changes real history, so it offers no Delete history.
        compose.onNodeWithContentDescription("Delete history").assertDoesNotExist()
        back()
        compose.onNodeWithContentDescription("Cancel selection").assertDoesNotExist()
        compose.onNodeWithText("Design preview · Sample data").assertIsDisplayed()
    }

    @Test fun archivedChatsLeaveTheListAndComeBack() {
        preview()
        longPress("Ravi")
        compose.onNodeWithContentDescription("Archive").performClick()
        compose.onNodeWithText("Archived (1)").assertIsDisplayed()
        compose.onAllNodesWithText("Ravi").assertCountEquals(0)
        compose.onNodeWithText("Archived (1)").performClick()
        compose.onNodeWithText("Ravi").assertIsDisplayed()
        longPress("Ravi")
        compose.onNodeWithContentDescription("Unarchive").performClick()
        compose.onNodeWithText("No archived chats").assertIsDisplayed()
    }

    @Test fun pinningStopsAtThreeChats() {
        preview()
        listOf("Ravi", "Anfield Crew", "Maya", "Design Circle").forEach { name ->
            longPress(name)
            compose.onNodeWithContentDescription("Pin").performClick()
        }
        // The fourth pin was refused, so exactly three pin icons show.
        compose.onAllNodesWithContentDescription("Pinned").assertCountEquals(3)
    }
}
