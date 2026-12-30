package org.yapmessenger.app

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AttachSheetUiTest {
    @get:Rule val compose = createComposeRule()

    private var cameras = 0; private var files = 0; private var galleries = 0; private var audios = 0
    private val sent = mutableListOf<Pair<List<android.net.Uri>, String>>()

    @Before fun noPermissionQuestion() {
        // The first open of the sheet asks for the photo permission once. These tests are about what is on screen, so it is marked as already asked.
        InstrumentationRegistry.getInstrumentation().targetContext.getSharedPreferences("yap_attach", 0).edit().putBoolean("asked_media", true).commit()
    }

    private fun choices() = AttachChoices(gallery = { galleries++ }, camera = { cameras++ }, files = { files++ }, audio = { audios++ }, send = { uris, caption -> sent += uris to caption })
    private fun actions() = AttachmentActions(pickFile = {}, sendVoice = { _, _ -> }, export = { _, done -> done(null) }, notice = null, dismissNotice = {}, setNotice = {})

    private fun show(preview: Boolean = false, attach: AttachChoices? = choices()) = compose.setContent {
        YapTheme {
            CompositionLocalProvider(LocalAttachmentActions provides actions()) {
                var draft by remember { mutableStateOf("") }
                ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), preview, draft, { draft = it }, false, "", {}, {}, {}, {}, {}, secure = true, attach = attach)
            }
        }
    }

    @Test fun theCameraButtonHidesWhileTypingAndComesBackWhenTheFieldIsEmpty() {
        show()
        compose.onNodeWithContentDescription("Take a photo").assertIsDisplayed()
        compose.onNode(hasSetTextAction()).performTextInput("hi")
        compose.onNodeWithContentDescription("Take a photo").assertDoesNotExist()
        compose.onNodeWithContentDescription("Attach").assertIsDisplayed()
        compose.onNode(hasSetTextAction()).performTextReplacement("")
        compose.onNodeWithContentDescription("Take a photo").assertIsDisplayed()
    }

    @Test fun theCameraButtonStartsTheCamera() {
        show()
        compose.onNodeWithContentDescription("Take a photo").performClick()
        assertEquals(1, cameras)
    }

    @Test fun theAttachButtonOpensTheSheetWithItsFourButtonsAndTheGridArea() {
        show()
        compose.onNodeWithText("Gallery").assertDoesNotExist()
        compose.onNodeWithContentDescription("Attach").performClick()
        compose.onNodeWithText("Gallery").assertIsDisplayed()
        compose.onNodeWithText("Camera").assertIsDisplayed()
        compose.onNodeWithText("Files").assertIsDisplayed()
        compose.onNodeWithText("Audio").assertIsDisplayed()
        compose.onNodeWithContentDescription("Drag to resize or close").assertIsDisplayed()
    }

    private fun sheet(access: MediaAccess, items: List<MediaItem> = emptyList()) {
        compose.setContent { YapTheme { AttachSheet(choices(), {}, accessNow = { access }, loadMedia = { items }) } }
        // The grid is filled on a background thread, so wait for it before looking.
        if (items.isNotEmpty() && access != MediaAccess.None) compose.waitUntil(15_000) {
            compose.onAllNodesWithContentDescription("Latest photos and videos").fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test fun withoutPhotoAccessTheSheetSaysSoAndTheButtonsStillWork() {
        sheet(MediaAccess.None)
        compose.onNodeWithText("Allow access").assertIsDisplayed()
        compose.onNodeWithText("The buttons above still work.", substring = true).assertIsDisplayed()
        compose.onNodeWithContentDescription("Latest photos and videos").assertDoesNotExist()
        compose.onNodeWithText("Gallery").performClick(); assertEquals(1, galleries)
        compose.onNodeWithText("Camera").performClick(); assertEquals(1, cameras)
        compose.onNodeWithText("Files").performClick(); assertEquals(1, files)
        compose.onNodeWithText("Audio").performClick(); assertEquals(1, audios)
    }

    @Test fun withOnlySomePhotosAllowedTheSheetOffersToChooseMore() {
        sheet(MediaAccess.Partial, listOf(MediaItem(android.net.Uri.parse("content://media/external/images/media/1"), false, 0, 1)))
        compose.onNodeWithText("Choose more photos").assertIsDisplayed()
        compose.onNodeWithText("Only the photos you allowed are shown.").assertIsDisplayed()
        compose.onNodeWithContentDescription("Latest photos and videos").assertIsDisplayed()
    }

    private fun item(n: Int, video: Boolean = false) = MediaItem(android.net.Uri.parse("content://media/external/${if (video) "video" else "images"}/media/$n"), video, if (video) 12_000 else 0, n.toLong())

    @Test fun withPhotoAccessTheSheetShowsTheGridAndSendsTheChosenOnesWithACaption() {
        sheet(MediaAccess.Full, listOf(item(3), item(2, video = true), item(1)))
        compose.onNodeWithText("Allow access").assertDoesNotExist()
        compose.onNodeWithContentDescription("Latest photos and videos").assertIsDisplayed()
        compose.onNodeWithContentDescription("Video 0:12").assertIsDisplayed()
        compose.onNodeWithText("0:12").assertIsDisplayed() // the duration badge
        compose.onNodeWithContentDescription("Send 1 selected").assertDoesNotExist()
        compose.onAllNodesWithContentDescription("Photo").onFirst().performClick()
        compose.onNodeWithContentDescription("Video 0:12").performClick()
        compose.onNodeWithContentDescription("Send 2 selected").assertIsDisplayed()
        compose.onNode(hasContentDescription("Caption") and hasSetTextAction()).performTextInput("a caption")
        compose.onNodeWithContentDescription("Send 2 selected").performClick()
        assertEquals(1, sent.size)
        assertEquals(2, sent[0].first.size)
        assertEquals("a caption", sent[0].second)
    }

    @Test fun onlyTenCanBeChosenAtOnce() {
        sheet(MediaAccess.Full, (1..12).map { item(it) })
        for (i in 0 until 11) {
            compose.onNodeWithContentDescription("Latest photos and videos").performScrollToIndex(minOf(i, 11))
            compose.onAllNodes(hasContentDescription("Photo") and isNotSelected()).onFirst().performClick()
        }
        compose.onNodeWithContentDescription("Send 10 selected").assertIsDisplayed()
        compose.onNodeWithText("You can choose up to 10 at a time.").assertIsDisplayed()
    }

    @Test fun thePreviewHasNeitherButtonAndSendsNothing() {
        show(preview = true)
        compose.onNodeWithContentDescription("Attach").assertDoesNotExist()
        compose.onNodeWithContentDescription("Take a photo").assertDoesNotExist()
    }

    @Test fun aChatThatCannotSendOffersNeitherButton() {
        show(attach = null)
        compose.onNodeWithContentDescription("Attach").assertDoesNotExist()
        compose.onNodeWithContentDescription("Take a photo").assertDoesNotExist()
    }
}
