package org.yapmessenger.app

import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The guided tap screens: one hold for groups, the admin's Let in popup, Start again and the plain-words problems. */
@RunWith(AndroidJUnit4::class)
class TapUiTest {
    @get:Rule val compose = createComposeRule()

    private val code = PairingCode(PairOffer("yap:v2:test", 0L, false), 30_000L, emptyList())

    private fun invite(phase: InvitePhase, nfc: NfcState = NfcState.On, onRestart: () -> Unit = {}, scan: () -> Unit = {}) {
        compose.setContent {
            YapTheme {
                GroupInviteContent(phase = phase, nfc = nfc, onRestart = onRestart, group = null, groupPhoto = null,
                    code = code, locked = false, status = "", scan = scan, back = {})
            }
        }
    }

    private fun join(phase: JoinPhase, nfc: NfcState = NfcState.On, onRestart: () -> Unit = {}, scan: () -> Unit = {}) {
        compose.setContent {
            YapTheme {
                GroupJoinContent(phase = phase, nfc = nfc, onRestart = onRestart, code = code, locked = false, hideNames = false, joinGroupName = "",
                    onJoinGroupName = {}, join = null, status = "", scan = scan, onSendJoinRequest = {}, back = {})
            }
        }
    }

    @Test fun adminSeesOneHoldAndTheQrBehindALink() {
        var scans = 0
        invite(InvitePhase.Tap, scan = { scans++ })
        compose.onNodeWithText("Hold phones", substring = true).assertIsDisplayed()
        compose.onNodeWithText("You'll get to say yes before they're let in.", substring = true).assertIsDisplayed()
        compose.onNode(hasText("Step 2 of 2")).assertDoesNotExist()
        compose.onNodeWithText("Scan their code").assertDoesNotExist()
        compose.onNodeWithText("No NFC? Use a QR code").performScrollTo().performClick()
        compose.onNodeWithText("Scan their code").performScrollTo().performClick()
        assertEquals(1, scans)
    }

    @Test fun aStuckTapCanStartAgain() {
        var restarts = 0
        invite(InvitePhase.Connecting, onRestart = { restarts++ })
        compose.onNodeWithText("Got their code").assertIsDisplayed()
        compose.onNodeWithText("Start again").performScrollTo().performClick()
        assertEquals(1, restarts)
    }

    @Test fun adminSeesTheRequestArrive() {
        invite(InvitePhase.Received)
        compose.onNodeWithText("Their join request is in").assertIsDisplayed()
    }

    @Test fun theLetInPopupAsksAndOnlyLetInLetsIn() {
        val log = mutableListOf<String>()
        compose.setContent { YapTheme { LetInDialog("Anfield Crew", name = null, groupPhoto = null, onLetIn = { log += "in" }, onNotNow = { log += "not now" }) } }
        compose.onNodeWithText("Let them into Anfield Crew?").assertIsDisplayed()
        compose.onNodeWithText("Not now").performClick()
        compose.onNodeWithText("Let in").performClick()
        assertEquals(listOf("not now", "in"), log)
    }

    @Test fun newcomerSeesTheSameOneHold() {
        join(JoinPhase.Tap)
        compose.onNodeWithText("Your request goes to them by itself.", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Ask to join").assertDoesNotExist()
    }

    @Test fun newcomerCanStartAgainWhileWaiting() {
        var restarts = 0
        join(JoinPhase.Connecting, onRestart = { restarts++ })
        compose.onNodeWithText("Start again").performScrollTo().performClick()
        assertEquals(1, restarts)
    }

    @Test fun eachProblemIsSaidInPlainWords() {
        var shown by androidx.compose.runtime.mutableStateOf(TapProblem.entries.first())
        compose.setContent { YapTheme { androidx.compose.foundation.layout.Column(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState())) { TapGuide(friendStepText(), emptyList(), shown, false, {}, null, null) } } }
        TapProblem.entries.forEach { p ->
            compose.runOnUiThread { shown = p }
            compose.onNodeWithText(p.what).performScrollTo().assertIsDisplayed()
            compose.onNodeWithText(p.fix).performScrollTo().assertIsDisplayed()
        }
    }

    @Test fun nfcOffOffersAButtonToTurnItOn() {
        var opened = 0
        compose.setContent { YapTheme { TapGuide(friendStepText(), emptyList(), TapProblem.NfcOff, false, { opened++ }, null, null) } }
        compose.onNodeWithText("Turn on NFC").performClick()
        assertEquals(1, opened)
    }

    @Test fun friendsGetOneClearStep() {
        compose.setContent { YapTheme { TapGuide(friendStepText(), emptyList(), null, false, {}, null, null) } }
        compose.onNodeWithText("One step").assertIsDisplayed()
        compose.onNodeWithText("Hold your phone against the back of your friend's phone.").assertIsDisplayed()
    }

    private fun friend(nfc: NfcState, problem: TapProblem? = null) {
        compose.setContent {
            YapTheme {
                PairingContent(nfc = nfc, tapProblem = problem, code = code, locked = false, searching = false, identity = "", status = "",
                    scan = {}, importPairing = { _, _ -> }, back = {})
            }
        }
    }

    @Test fun addAFriendLeadsWithTappingAndKeepsTheQrAsBackup() {
        friend(NfcState.On)
        compose.onNodeWithText("Hold phones", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Both phones swap codes at once.", substring = true).assertIsDisplayed()
        // The QR code is not on the page: it waits in a sheet behind one small link.
        compose.onNodeWithText("Scan their code").assertDoesNotExist()
        compose.onNodeWithText("No NFC? Use a QR code").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Add with a QR code").assertIsDisplayed()
        compose.onNodeWithText("Scan their code").assertExists()
    }

    @Test fun addAFriendCanStartAgainAfterATapGoesWrong() {
        var restarts = 0
        compose.setContent {
            YapTheme {
                PairingContent(nfc = NfcState.On, code = code, locked = false, searching = true, identity = "", status = "",
                    scan = {}, importPairing = { _, _ -> }, onRestart = { restarts++ }, back = {})
            }
        }
        compose.onNodeWithText("Start again").performScrollTo().performClick()
        assertEquals(1, restarts)
    }

    @Test fun addAFriendWithNfcOffExplainsAndOffersTheSwitch() {
        friend(NfcState.Off, TapProblem.NfcOff)
        compose.onNodeWithText(TapProblem.NfcOff.what).assertIsDisplayed()
        compose.onNodeWithText("Turn on NFC").assertIsDisplayed()
    }

    @Test fun addAFriendWithoutNfcLeadsWithTheQrAndSaysWhy() {
        friend(NfcState.None)
        compose.onNodeWithText("This phone has no NFC, so you add friends with a QR code.").assertIsDisplayed()
        compose.onNodeWithText("Hold phones", substring = true).assertDoesNotExist()
    }

    @Test fun theLetInPopupNamesThePersonAsTheirPhoneDoes() {
        compose.setContent { YapTheme { LetInDialog("Anfield Crew", name = "Ravi", groupPhoto = null, onLetIn = {}, onNotNow = {}) } }
        compose.onNodeWithText("Let Ravi into Anfield Crew?").assertIsDisplayed()
        compose.onNodeWithText("is the name on the phone you just tapped", substring = true).assertIsDisplayed()
    }

    @Test fun adminSeesTheNameOnTheRequest() {
        compose.setContent {
            YapTheme {
                GroupInviteContent(phase = InvitePhase.Received, nfc = NfcState.On, group = null, groupPhoto = null,
                    code = code, locked = false, status = "", scan = {}, back = {}, requester = "Ravi")
            }
        }
        compose.onNodeWithText("Ravi's join request is in").assertIsDisplayed()
    }

    @Test fun afterATapTheScreenSaysItIsLinkingUp() {
        compose.setContent {
            YapTheme {
                PairingContent(nfc = NfcState.On, code = code, locked = false, searching = false, identity = "", status = "",
                    scan = {}, importPairing = { _, _ -> }, back = {}, tapped = true)
            }
        }
        compose.onNodeWithText("Linking up…").assertIsDisplayed()
        compose.onNodeWithText("Got their code").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("No NFC? Use a QR code").assertDoesNotExist()
    }

    @Test fun aNewFriendGetsSayHello() {
        val friend = SecureContact("c1", "Ravi", ready = true, phase = "", fingerprint = "", route = "")
        var opened = ""
        compose.setContent {
            YapTheme {
                PairingContent(nfc = NfcState.On, code = PairingCode(PairOffer("yap:v2:test", 0L, false), 30_000L, listOf(friend)), locked = false, searching = false, identity = "", status = "",
                    scan = {}, importPairing = { _, _ -> }, back = {}, openChat = { opened = it })
            }
        }
        compose.onNodeWithText("You and Ravi", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Say hello").performScrollTo().performClick()
        assertEquals("c1", opened)
    }

    @Test fun aFriendRequestSaysItWasNotCheckedAndOnlyAcceptAccepts() {
        val log = mutableListOf<String>()
        compose.setContent { YapTheme { FriendRequestDialog("Ravi", "Anfield Crew", onAccept = { log += "accept" }, onIgnore = { log += "ignore" }, onNotNow = { log += "later" }) } }
        compose.onNodeWithText("Ravi wants to be friends").assertIsDisplayed()
        compose.onNodeWithText("haven't checked them in person", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Not now").performClick()
        compose.onNodeWithText("Ignore").performClick()
        compose.onNodeWithText("Accept").performClick()
        assertEquals(listOf("later", "ignore", "accept"), log)
    }

    private val people = listOf(
        GroupPerson("me", "You", "superadmin", me = true),
        GroupPerson("k2", "Priya", "member", me = false),
        GroupPerson("k3", "Ravi", "member", me = false, friend = true),
        GroupPerson("k4", "Maya", "member", me = false),
        GroupPerson("k5", "Sam", "member", me = false))

    @Test fun membersShowAddAsFriendAndWhereEachRequestStands() {
        val added = mutableListOf<String>(); val accepted = mutableListOf<String>()
        val group = SecureGroup("g1", 5, true, me = "me", people = people)
        val requests = listOf(FriendRequestView("r1", "k4", "Maya", "g1", incoming = false, state = "requested"),
            FriendRequestView("r2", "k5", "Sam", "g1", incoming = true, state = "waiting"))
        compose.setContent { YapTheme { RealGroupDetailsContent(group = group, groupPhoto = null, hideNames = false, messages = emptyList(), images = emptyMap(),
            back = {}, message = {}, invite = {}, friendRequests = requests, onAddFriend = { added += it }, onAcceptFriend = { accepted += it }) } }
        compose.onNodeWithText("View all 5").performScrollTo().performClick()
        compose.onNodeWithText("Friend").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Friend request sent").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Accept friend request").performScrollTo().performClick()
        compose.onNodeWithText("Add as friend").performScrollTo().performClick()
        assertEquals(listOf("k2"), added)
        assertEquals(listOf("r2"), accepted)
    }
}
