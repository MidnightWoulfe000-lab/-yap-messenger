package org.yapmessenger.app

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AttachmentUiTest {
    @get:Rule val compose = createComposeRule()

    private fun actions(notice: String? = null, picked: () -> Unit = {}) = AttachmentActions(
        pickFile = picked, sendVoice = { _, _ -> }, export = { _, done -> done(null) }, notice = notice, dismissNotice = {}, setNotice = {})

    private fun chat(messages: List<ChatMessage>, provide: AttachmentActions?) = compose.setContent {
        YapTheme {
            CompositionLocalProvider(LocalAttachmentActions provides provide) {
                ConversationScreen(ChatSummary("secure:c", "Sam", ""), messages, false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true)
            }
        }
    }

    private fun file(state: Int = 3, mine: Boolean = false, noSpace: Boolean = false) = ChatMessage(mine, "notes.txt", id = 1, createdAt = 1_760_000_000_000L,
        sender = if (mine) null else "Sam", fileName = "notes.txt", fileSize = "3 KB",
        attachment = AttachmentRef("f1", 3, "notes.txt", "text/plain", 3_000, state = state, encryptedSize = 3_016, received = 1_000, noSpace = noSpace))

    @Test fun theComposerOffersFilesAndVoiceNotesOnlyWhereTheyCanBeSent() {
        chat(emptyList(), null)
        compose.onNodeWithContentDescription("Attach").assertDoesNotExist()
        compose.onNodeWithContentDescription("Hold to record a voice note").assertDoesNotExist()
    }

    @Test fun anEmptyFieldShowsTheMicrophoneNotSend() {
        chat(emptyList(), actions())
        compose.onNodeWithContentDescription("Hold to record a voice note").assertIsDisplayed()
        compose.onNodeWithContentDescription("Send").assertDoesNotExist()
    }

    @Test fun typingSwapsTheMicrophoneForSend() {
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions()) {
                    var draft by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf("") }
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), false, draft, { draft = it }, false, "", {}, {}, {}, {}, {}, secure = true)
                }
            }
        }
        compose.onNode(hasSetTextAction()).performTextInput("hi")
        compose.onNodeWithContentDescription("Send").assertIsEnabled()
        compose.onNodeWithContentDescription("Hold to record a voice note").assertDoesNotExist()
        compose.onNode(hasSetTextAction()).performTextReplacement("")
        compose.onNodeWithContentDescription("Hold to record a voice note").assertIsDisplayed()
    }

    @Test fun theAttachMenuOffersPhotoAndFile() {
        var photos = 0
        compose.setContent {
            YapTheme {
                CompositionLocalProvider(LocalAttachmentActions provides actions()) {
                    ConversationScreen(ChatSummary("secure:c", "Sam", ""), emptyList(), false, "", {}, false, "", {}, {}, {}, {}, {}, secure = true, onPhoto = { photos++ })
                }
            }
        }
        compose.onNodeWithContentDescription("Attach").performClick()
        compose.onNodeWithText("Photo").assertIsDisplayed()
        compose.onNodeWithText("File").assertIsDisplayed()
        compose.onNodeWithText("Photo").performClick()
        assertEquals(1, photos)
    }

    @Test fun theFileAndMicrophoneButtonsAreThere() {
        var picked = 0
        chat(emptyList(), actions(picked = { picked++ }))
        compose.onNodeWithContentDescription("Hold to record a voice note").assertIsDisplayed()
        compose.onNodeWithContentDescription("Attach").performClick()
        compose.onNodeWithText("File").performClick()
        assertEquals(1, picked)
    }

    @Test fun aReceivedFileWarnsBeforeItIsOpened() {
        chat(listOf(file()), actions())
        compose.onNodeWithText("notes.txt").assertIsDisplayed()
        compose.onNodeWithText("3 KB").assertIsDisplayed()
        compose.onNodeWithText("notes.txt").performClick()
        compose.onNodeWithText("Only open it if you trust the sender", substring = true).assertIsDisplayed()
        compose.onNodeWithText("Open with…").assertIsDisplayed()
        compose.onNodeWithText("Share…").assertIsDisplayed()
        compose.onNodeWithText("Cancel").performClick()
        compose.onNodeWithText("Open with…").assertDoesNotExist()
    }

    @Test fun aFileThatIsStillArrivingShowsItsProgress() {
        chat(listOf(file(state = 1)), actions())
        compose.onNodeWithText("Receiving · 33%").assertIsDisplayed()
    }

    @Test fun aFileRefusedForSpaceSaysSo() {
        chat(listOf(file(state = 0, noSpace = true)), actions())
        compose.onNodeWithText("Not saved · attachment storage is full").assertIsDisplayed()
    }

    @Test fun aVoiceNoteShowsItsLengthAndAPlayButton() {
        val voice = ChatMessage(false, "Voice note", id = 2, createdAt = 1_760_000_000_000L, sender = "Sam", fileName = "voice-note.m4a", fileSize = "20 KB",
            attachment = AttachmentRef("v1", 2, "voice-note.m4a", "audio/mp4", 20_000, state = 3, encryptedSize = 20_016, voiceMs = 7_000))
        chat(listOf(voice), actions())
        compose.onNodeWithContentDescription("Voice note, 0:07").assertExists()
        compose.onNodeWithText("0:07").assertIsDisplayed()
        compose.onNodeWithContentDescription("Play voice note").assertIsDisplayed()
    }

    @Test fun aSendFailureIsShown() {
        chat(emptyList(), actions(notice = BigFilesMessage))
        compose.onNodeWithText(BigFilesMessage).assertIsDisplayed()
    }

    @Test fun theStorageSettingShowsTheLimitAndChangesIt() {
        var chosen = 0L
        compose.setContent { YapTheme { AttachmentStorageSection(5L * 1024 * 1024 * 1024, 300L * 1024 * 1024, 0, { chosen = it }) } }
        compose.onNodeWithText("300.0 MB used of 5 GB").assertIsDisplayed()
        compose.onNodeWithContentDescription("Limit 10 GB").performClick()
        assertEquals(10L * 1024 * 1024 * 1024, chosen)
    }

    @Test fun aFullStoreSaysSoPlainly() {
        compose.setContent { YapTheme { AttachmentStorageSection(1L * 1024 * 1024 * 1024, 1L * 1024 * 1024 * 1024, 2, {}) } }
        compose.onNodeWithText("The limit is reached.", substring = true).assertIsDisplayed()
        compose.onNodeWithText("2 incoming attachments were not saved", substring = true).assertIsDisplayed()
    }
}
