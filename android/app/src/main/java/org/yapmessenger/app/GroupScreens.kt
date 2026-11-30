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

/** A member is shown by a short form of its key: a group's records hold no names. */
internal fun memberLabel(key: String, me: String) = if (key == me) "You" else "Member ${key.take(8)}"

/**
 * Making a group. Only choices the engine really has: group scramble is a setting made once, here, and
 * shown before anyone joins. The collective option is not offered: it is a switch on a group that exists.
 */
@Composable
internal fun GroupCreateScreen(model: SecureModel, back: () -> Unit, invite: (String) -> Unit) {
    var scramble by remember { mutableStateOf(false) }
    // The group exists as soon as the engine says so; the next step is to invite the second founder.
    LaunchedEffect(model.createdGroup) { model.createdGroup?.let { model.createdGroup = null; invite(it) } }
    Column(Modifier.fillMaxSize()) {
        PageHeader("New group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            InfoNote("A group needs two people to start. After you create it, the next step shows a code: the second person scans yours and you scan theirs.")
            FormCard("Group scramble") {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "A member removed by a vote has this group wiped from their phone when it reaches them. Best effort only: it cannot be guaranteed. Everyone is told before joining, and it cannot be changed later.",
                        color = Soft, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f).padding(end = 12.dp)
                    )
                    Switch(checked = scramble, onCheckedChange = { scramble = it })
                }
            }
            ArrowButton("Create group", { model.createGroup(scramble) }, enabled = !model.locked)
            Spacer(Modifier.height(24.dp))
        }
    }
}

/** What the code screen says while a group invitation or a group join is in progress. */
@Composable
internal fun GroupFlowBanner(model: SecureModel) {
    val inviting = model.inviteGroup != null
    if (!inviting && !model.joinGroupScan) return
    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        InfoNote(
            if (inviting) "Inviting someone to a group. Show your code and scan theirs."
            else "Joining a group. Scan the code of someone in it, and let them scan yours."
        )
        for (join in model.snapshot.joins) {
            if (join.inviter == inviting) when (join.state) {
                "invitation_received" -> if (!inviting) ArrowButton("Ask to join", { model.sendJoinRequest(join.attempt) })
                "request_sent" -> InfoNote("Request sent. The group shows in your chats as \"Waiting to be let in\" until you are let in.")
                "request_received" -> InfoNote("Request received. The group's rules decide when they are let in.")
                else -> {}
            }
        }
    }
}

/**
 * Group details from real data only. Members have no names in a group's records, so each is shown by a
 * short form of its member key; "You" marks this phone. Open removal votes and join requests are the
 * engine's own lists. Nothing is invented: no pictures, no counts the log does not give.
 */
@Composable
internal fun RealGroupDetailsScreen(
    group: SecureGroup?, model: SecureModel, back: () -> Unit, message: () -> Unit, invite: (String) -> Unit
) {
    var all by remember { mutableStateOf(false) }
    var confirmLeave by remember { mutableStateOf(false) }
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
            if (group.member) ArrowButton("Invite someone", { invite(group.id) }, icon = Icons.Default.PersonAdd)
            else InfoNote("You are not a member of this group now. You cannot read or send new messages.")
            if (group.member && group.requests.isNotEmpty()) FormCard("Asking to join") {
                group.requests.forEachIndexed { index, request ->
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                        Text(memberLabel(request.candidate, group.me), color = White, style = MaterialTheme.typography.titleMedium)
                        Text(
                            "${request.approvals} approval" + (if (request.approvals == 1) "" else "s") +
                                if (request.mine) " · you brought them" else "",
                            color = Soft, style = MaterialTheme.typography.bodyMedium
                        )
                        Row {
                            if (!request.approvedByMe && !request.mine) {
                                TextButton({ model.approveJoin(group.id, request.proposal) }, Modifier.heightIn(min = 48.dp)) { Text("Approve") }
                            }
                            if (request.mine) {
                                TextButton({ model.admitJoin(group.id, request.proposal) }, Modifier.heightIn(min = 48.dp)) { Text("Let in") }
                            }
                        }
                    }
                }
            }
            if (group.member && group.removals.isNotEmpty()) FormCard("Removal votes") {
                group.removals.forEachIndexed { index, removal ->
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                        Text("Remove ${memberLabel(removal.target, group.me)}?", color = White, style = MaterialTheme.typography.titleMedium)
                        Text("${removal.supporters} of ${removal.threshold} votes needed", color = Soft, style = MaterialTheme.typography.bodyMedium)
                        if (!removal.voted && removal.target != group.me) {
                            TextButton({ model.voteRemoval(group.id, removal.proposal) }, Modifier.heightIn(min = 48.dp)) { Text("Vote to remove") }
                        }
                    }
                }
            }
            FormCard(if (all) "All ${keys.size} members" else "Members") {
                (if (all) keys else keys.take(4)).forEachIndexed { index, key ->
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        YapAvatar(if (key == group.me) "You" else key.take(2), size = 40)
                        Text(
                            memberLabel(key, group.me),
                            color = White, style = MaterialTheme.typography.titleMedium,
                            modifier = Modifier.weight(1f).padding(start = 14.dp)
                        )
                        val open = group.removals.any { it.target == key }
                        if (group.member && key != group.me && !open) {
                            TextButton({ model.proposeRemoval(group.id, key) }, Modifier.heightIn(min = 48.dp)) { Text("Propose removal") }
                        }
                    }
                }
                if (keys.size > 4) {
                    TextButton(onClick = { all = !all }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(if (all) "Show fewer" else "View all ${keys.size}")
                    }
                }
            }
            if (group.member) {
                TextButton({ confirmLeave = true }, Modifier.heightIn(min = 48.dp)) { Text("Leave group", color = Coral) }
            } else {
                TextButton({ model.leaveGroupHere(group.id); back() }, Modifier.heightIn(min = 48.dp)) { Text("Remove from this phone") }
            }
            Spacer(Modifier.height(24.dp))
        }
        if (confirmLeave) AlertDialog(
            onDismissRequest = { confirmLeave = false },
            title = { Text("Leave this group?") },
            text = { Text("You will stop receiving its messages. The others drop you without a vote and change the group keys, so you cannot read what is sent after.") },
            confirmButton = { TextButton({ confirmLeave = false; model.leaveGroup(group.id) }) { Text("Leave") } },
            dismissButton = { TextButton({ confirmLeave = false }) { Text("Stay") } }
        )
    }
}
