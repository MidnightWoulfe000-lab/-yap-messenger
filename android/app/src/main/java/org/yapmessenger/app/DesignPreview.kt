package org.yapmessenger.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.time.LocalDate
import java.time.ZoneId

/** Explicitly labelled, read-only fixtures. Never passed to the Bluetooth transport. */
private fun sampleTime(hour: Int, minute: Int, daysAgo: Long = 0) =
    LocalDate.now().minusDays(daysAgo).atTime(hour, minute).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()

/** Spans several days so the preview shows day separators: last week, yesterday late evening, then today. */
internal val previewMessages = listOf(
    ChatMessage(false, "Are you coming to the match on Saturday?", id = 98, createdAt = sampleTime(18, 40, daysAgo = 4)),
    ChatMessage(true, "Wouldn't miss it.", id = 99, createdAt = sampleTime(18, 52, daysAgo = 4)),
    ChatMessage(false, "Still up? Lost my notes from today.", id = 100, createdAt = sampleTime(22, 0, daysAgo = 1)),
    ChatMessage(false, "Are you still around Anfield?", id = 101, createdAt = sampleTime(14, 20)),
    ChatMessage(true, "Yeah, just left the shop.", id = 102, createdAt = sampleTime(14, 23),
        acknowledgedAt = sampleTime(14, 23), recipientReceiptAt = sampleTime(14, 23)),
    ChatMessage(false, "Nice. Can you send the notes?", id = 103, createdAt = sampleTime(14, 24)),
    ChatMessage(false, "Voice note", id = 110, createdAt = sampleTime(14, 24),
        attachment = AttachmentRef(PreviewVoiceId, 2, "voice.m4a", "audio/mp4", 41_000, state = 3, voiceMs = 34_000)),
    ChatMessage(true, "Voice note", id = 111, createdAt = sampleTime(14, 24),
        attachment = AttachmentRef(PreviewVoiceId, 2, "voice.m4a", "audio/mp4", 22_000, state = 3, voiceMs = 12_000)),
    ChatMessage(true, "meeting_notes.pdf", "Delivered", id = 104, createdAt = sampleTime(14, 25),
        acknowledgedAt = sampleTime(14, 26), fileName = "meeting_notes.pdf", fileSize = "2.4 MB", recipientReceiptAt = sampleTime(14, 28)),
    ChatMessage(true, "Meeting at the café?", id = 105, createdAt = sampleTime(14, 28),
        acknowledgedAt = sampleTime(14, 28))
)

internal fun previewConversation(chat: String): List<ChatMessage> = when (chat) {
    "anfield" -> listOf(ChatMessage(false, "See you there.", id = 201, createdAt = sampleTime(14, 14)))
    "design" -> listOf(ChatMessage(false, "New mockups are in", id = 202, createdAt = sampleTime(12, 11, daysAgo = 1)))
    "maya" -> listOf(ChatMessage(false, "route_map.jpg", id = 203, createdAt = sampleTime(13, 3), fileName = "route_map.jpg", fileSize = "Sample attachment"))
    "updates" -> listOf(ChatMessage(false, "Explore the design preview. These are sample messages, not live network updates.", id = 204, createdAt = sampleTime(11, 47, daysAgo = 9)))
    else -> previewMessages
}

private fun previewTime(chat: String) = chatListTime(previewConversation(chat).last().createdAt)

internal val previewChats = listOf(
    ChatSummary("ravi", "Ravi", "You: Meeting at the café?", previewTime("ravi"), photo = sampleAvatarPhoto(3)),
    ChatSummary("anfield", "Anfield Crew", "Priya: See you there.", previewTime("anfield"), 3, true),
    ChatSummary("maya", "Maya", "File: route_map.jpg", previewTime("maya"), photo = sampleAvatarPhoto(4)),
    ChatSummary("design", "Design Circle", "Arjun: New mockups are in", previewTime("design"), group = true),
    ChatSummary("updates", "Yap updates", "What's new in Yap", previewTime("updates"))
)

@Composable
internal fun GroupDetailsScreen(chat: ChatSummary, back: () -> Unit, message: () -> Unit) {
    var dialog by remember { mutableStateOf("") }
    var all by remember { mutableStateOf(false) }
    val members = listOf("Ravi", "Maya", "Priya", "Arjun", "Sam", "Alex")
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Group details", back)
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            YapAvatar(group = true, size = 80)
            Spacer(Modifier.height(8.dp))
            Text(chat.name, style = MaterialTheme.typography.headlineMedium, color = YapSheetPalette.StageText)
            Text("6 members · Sample group", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodySmall)
        }
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                YapSheetPrimaryButton("Message", onClick = message, icon = Icons.Default.ChatBubbleOutline)
                FormCard(if (all) "All 6 members" else "Members") {
                    (if (all) members else members.take(4)).forEachIndexed { index, name ->
                        if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            YapAvatar(name, size = 40, avatar = SampleAvatars[listOf(3, 4, 10, 6, 14, 2)[index]])
                            Text(
                                name,
                                color = YapSheetPalette.SheetInk,
                                style = MaterialTheme.typography.titleMedium,
                                modifier = Modifier.weight(1f).padding(start = 14.dp)
                            )
                        }
                    }
                    TextButton(onClick = { all = !all }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(if (all) "Show fewer" else "View all 6", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                    }
                }
                YapSheetActionRow(
                    title = "Membership requests",
                    subtitle = "Review invitations and requests",
                    icon = Icons.Default.GroupAdd,
                    onClick = { dialog = "Membership requests" }
                )
                YapSheetInfoBanner("This is a read-only design preview. Group messaging and membership requests are planned; no invitations are sent here.")
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (dialog.isNotEmpty()) AlertDialog(
        onDismissRequest = { dialog = "" },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text(dialog) },
        text = { Text("This is a read-only design preview. Group messaging and membership requests are planned; no invitations are sent here.") },
        confirmButton = {
            TextButton(onClick = { dialog = "" }) {
                Text("Close", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
            }
        }
    )
}

/** The design preview's sample voice note has no recording, so its bars are a fixed sample shape. */
internal const val PreviewVoiceId = "preview-voice-note"
internal val previewVoiceShape = floatArrayOf(
    .2f, .35f, .6f, .45f, .8f, .55f, .3f, .7f, .9f, .65f, .4f, .25f, .5f, .75f, .6f, .35f, .2f, .45f,
    .85f, 1f, .7f, .5f, .3f, .55f, .4f, .65f, .8f, .5f, .3f, .2f, .45f, .6f, .35f, .25f, .15f, .1f
)
