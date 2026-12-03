package org.yapmessenger.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Chooses the chats a message is forwarded to. Only chats this phone can send to are offered. */
@Composable
internal fun ForwardPicker(chats: List<ChatSummary>, count: Int, dismiss: () -> Unit, send: (List<String>) -> Unit) {
    var chosen by rememberSaveable { mutableStateOf(listOf<String>()) }
    AlertDialog(
        onDismissRequest = dismiss,
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text(if (count == 1) "Forward message to…" else "Forward $count messages to…") },
        text = {
            if (chats.isEmpty()) Text("There are no other chats to forward to yet.")
            else LazyColumn(Modifier.heightIn(max = 360.dp)) {
                items(chats, key = { it.id }) { c ->
                    val on = c.id in chosen
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp)
                            .clickable(role = Role.Checkbox) { chosen = if (on) chosen - c.id else chosen + c.id }
                            .semantics(mergeDescendants = true) { stateDescription = if (on) "Selected" else "Not selected" },
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Checkbox(on, null)
                        Spacer(Modifier.width(8.dp))
                        Text(c.name, color = YapSheetPalette.SheetInk, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { send(chosen) }, enabled = chosen.isNotEmpty(), modifier = Modifier.heightIn(min = 48.dp)) {
                Text(if (chosen.size > 1) "Send to ${chosen.size} chats" else "Send", fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = { TextButton(onClick = dismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
}
