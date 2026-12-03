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

/** The guided tap screens: the step text, the admin's Add / Cancel gate and the plain-words problems. */
@RunWith(AndroidJUnit4::class)
class TapUiTest {
    @get:Rule val compose = createComposeRule()

    private val code = PairingCode(PairOffer("yap:v2:test", 0L, false), 30_000L, emptyList())

    private fun invite(phase: AdminPhase, problem: TapProblem? = null, onAdd: () -> Unit = {}, back: () -> Unit = {}, scan: () -> Unit = {}) {
        compose.setContent {
            YapTheme {
                GroupInviteContent(phase = phase, newcomerName = "Ravi", problem = problem, onAdd = onAdd, group = null, groupPhoto = null,
                    code = code, locked = false, received = phase == AdminPhase.Received, status = "", scan = scan, back = back)
            }
        }
    }

    private fun join(phase: NewcomerPhase, problem: TapProblem? = null, scan: () -> Unit = {}) {
        compose.setContent {
            YapTheme {
                GroupJoinContent(phase = phase, problem = problem, code = code, locked = false, hideNames = false, joinGroupName = "",
                    onJoinGroupName = {}, join = null, status = "", scan = scan, onSendJoinRequest = {}, back = {})
            }
        }
    }

    @Test fun adminStepOneTellsThemWhatToDoAndAlwaysOffersTheQr() {
        var scans = 0
        invite(AdminPhase.First, scan = { scans++ })
        compose.onNodeWithText("Step 1 of 2").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Hold the newcomer's phone against the back of yours.").assertIsDisplayed()
        compose.onNodeWithText("Use the QR code instead").performScrollTo().performClick()
        assertEquals(1, scans)
    }

    @Test fun adminGateAsksWhoItIsAndOnlyAddMovesOn() {
        val log = mutableListOf<String>()
        invite(AdminPhase.Confirm, onAdd = { log += "add" }, back = { log += "cancel" })
        compose.onNodeWithText("Got Ravi's code ✓").assertIsDisplayed()
        compose.onNodeWithText("Ravi wants to join the group. Add them?").assertIsDisplayed()
        // Step 2 is not on offer yet.
        compose.onNode(hasText("Step 2 of 2")).assertDoesNotExist()
        compose.onNodeWithText("Cancel").performScrollTo().performClick()
        assertEquals(listOf("cancel"), log)
        compose.onNodeWithText("Add").performScrollTo().performClick()
        assertEquals(listOf("cancel", "add"), log)
    }

    @Test fun adminStepTwoReversesTheDirection() {
        invite(AdminPhase.Second)
        compose.onNodeWithText("Got Ravi's code ✓").assertIsDisplayed()
        compose.onNodeWithText("Step 2 of 2").performScrollTo().assertIsDisplayed()
        compose.onNodeWithText("Hold your phone against the back of Ravi's phone.").assertIsDisplayed()
    }

    @Test fun adminSeesTheRequestArrive() {
        invite(AdminPhase.Received)
        compose.onNodeWithText("Ravi's join request is in ✓").assertIsDisplayed()
    }

    @Test fun newcomerStepsMirrorTheAdmin() {
        join(NewcomerPhase.First)
        compose.onNodeWithText("Step 1 of 2").assertIsDisplayed()
        compose.onNodeWithText("Hold your phone against the back of the inviter's phone.").assertIsDisplayed()
    }

    @Test fun newcomerStepTwoReadsTheirCode() {
        var scans = 0
        join(NewcomerPhase.Second, scan = { scans++ })
        compose.onNodeWithText("Step 2 of 2").assertIsDisplayed()
        compose.onNodeWithText("Now hold the inviter's phone against the back of yours.").assertIsDisplayed()
        compose.onNodeWithText("They have your code ✓").assertIsDisplayed()
        compose.onNodeWithText("Use the QR code instead").performScrollTo().performClick()
        assertEquals(1, scans)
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
        compose.onNodeWithText("Hold your phone against the back of your friend's phone.").assertIsDisplayed()
        compose.onNodeWithText("Both of you need Yap open on this screen.").assertIsDisplayed()
        // The QR code is not on the page: it waits in a sheet behind one small link.
        compose.onNodeWithText("Scan their code").assertDoesNotExist()
        compose.onNodeWithText("No NFC? Use a QR code").performScrollTo().performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Add with a QR code").assertIsDisplayed()
        compose.onNodeWithText("Scan their code").assertExists()
    }

    @Test fun addAFriendWithNfcOffExplainsAndOffersTheSwitch() {
        friend(NfcState.Off, TapProblem.NfcOff)
        compose.onNodeWithText(TapProblem.NfcOff.what).assertIsDisplayed()
        compose.onNodeWithText("Turn on NFC").assertIsDisplayed()
    }

    @Test fun addAFriendWithoutNfcLeadsWithTheQrAndSaysWhy() {
        friend(NfcState.None)
        compose.onNodeWithText("This phone has no NFC, so you add friends with a QR code.").assertIsDisplayed()
        compose.onNodeWithText("Hold your phone against the back of your friend's phone.").assertDoesNotExist()
    }
}
