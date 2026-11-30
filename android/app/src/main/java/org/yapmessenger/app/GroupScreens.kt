package org.yapmessenger.app

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/**
 * Group details from real data only. Members have no names in a group's records, so each is
 * shown by a short form of its member key; "You" marks this phone. Nothing here is invented:
 * no people's pictures, no counts the log does not give, no "membership requests" list until
 * there is one to show.
 */
@Composable
internal fun RealGroupDetailsScreen(group: SecureGroup?, back: () -> Unit, message: () -> Unit) {
    var all by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageHeader("Group details", back)
        if (group == null) {
            InfoNote("This group is not on this phone any more.")
            return@Column
        }
        val keys = group.keys.sortedBy { if (it == group.me) "" else it }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            YapAvatar(group = true, size = 112)
            Text("Group", style = MaterialTheme.typography.headlineLarge, color = White)
            Text(
                "${group.members} members" + if (group.collective) " · Collective" else "",
                color = Soft, style = MaterialTheme.typography.bodyLarge
            )
            ArrowButton("Message", message, icon = Icons.Default.ChatBubbleOutline)
            FormCard(if (all) "All ${keys.size} members" else "Members") {
                (if (all) keys else keys.take(4)).forEachIndexed { index, key ->
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        YapAvatar(if (key == group.me) "You" else key.take(2), size = 40)
                        Text(
                            if (key == group.me) "You" else "Member ${key.take(8)}",
                            color = White, style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.weight(1f).padding(start = 14.dp)
                        )
                    }
                }
                if (keys.size > 4) {
                    TextButton(onClick = { all = !all }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(if (all) "Show fewer" else "View all ${keys.size}")
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
