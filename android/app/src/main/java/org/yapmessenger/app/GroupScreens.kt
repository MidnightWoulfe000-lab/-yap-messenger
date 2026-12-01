package org.yapmessenger.app

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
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

/** One step of a flow: a number, a tick once done, or a spinner while it waits on someone else. */
@Composable
private fun StepRow(number: Int, title: String, detail: String, done: Boolean = false, waiting: Boolean = false, active: Boolean = true) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
        Box(Modifier.size(28.dp), contentAlignment = Alignment.Center) {
            when {
                done -> Icon(Icons.Default.CheckCircle, null, tint = Lime, modifier = Modifier.size(26.dp))
                waiting -> CircularProgressIndicator(Modifier.size(22.dp), color = Lime, strokeWidth = 2.dp)
                else -> Text("$number", color = if (active) White else Soft, style = MaterialTheme.typography.titleMedium)
            }
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = if (active || done || waiting) White else Soft, style = MaterialTheme.typography.titleMedium)
            Text(detail, color = Soft, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Inviting someone into a group: our code, marked for the group, and where their request has got to. */
@Composable
internal fun GroupInviteScreen(model: SecureModel, scan: () -> Unit, startNearby: () -> Unit, back: () -> Unit, groupId: String? = null) {
    val id = groupId ?: model.inviteGroup
    val group = model.snapshot.groups.firstOrNull { it.id == id }
    val code = rememberPairingCode(model, startNearby, inviteGroup = id)
    val received = model.snapshot.joins.any { it.inviter && it.state == "request_received" }
    Column(Modifier.fillMaxSize().background(Ink)) {
        // A group has no name in its records, so it is called "Group" everywhere, as in the chats list.
        PageHeader("Invite to Group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                YapAvatar(group = true, size = 52)
                Column(Modifier.padding(start = 14.dp)) {
                    Text("Group", color = White, style = MaterialTheme.typography.titleLarge)
                    if (group != null) Text("${group.members} member" + if (group.members == 1) "" else "s", color = Soft, style = MaterialTheme.typography.bodyMedium)
                }
            }
            Text("This code invites the person into this group, not just as a friend. They scan it, then you scan theirs.", color = Soft,
                style = MaterialTheme.typography.bodyLarge, modifier = Modifier.fillMaxWidth())
            PairingCodeView(code, model.locked)
            Button(onClick = scan, enabled = !model.locked && code.offer != null, modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                Icon(Icons.Outlined.QrCodeScanner, null, modifier = Modifier.size(20.dp)); Spacer(Modifier.width(8.dp)); Text("Scan their code")
            }
            FormCard {
                if (received) StepRow(1, "Request received", "The group's rules decide when they are let in. You can see it under the group's details.", done = true)
                else StepRow(1, "Waiting for them to scan", "Keep both phones close while they connect.", waiting = true)
            }
            StatusNoteText(model.status, model.locked)
            if (received) ArrowButton("Done", back, icon = Icons.Default.Check)
            Spacer(Modifier.height(24.dp))
        }
    }
}

/** Joining a group: scan someone who is in it. Showing our own code is the second choice. */
@Composable
internal fun GroupJoinScreen(model: SecureModel, scan: () -> Unit, startNearby: () -> Unit, back: () -> Unit) {
    val code = rememberPairingCode(model, startNearby, joinGroup = true)
    var showCode by remember { mutableStateOf(false) }
    val join = model.snapshot.joins.firstOrNull { !it.inviter }
    val scanned = join != null
    val sent = join?.state == "request_sent"
    Column(Modifier.fillMaxSize().background(Ink)) {
        PageHeader("Join a group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text("Someone who is already in the group has to scan you, or you scan them. Meet in person first.", color = Soft,
                style = MaterialTheme.typography.bodyLarge)
            Button(onClick = scan, enabled = !model.locked && code.offer != null, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
                Icon(Icons.Outlined.QrCodeScanner, null, modifier = Modifier.size(20.dp)); Spacer(Modifier.width(8.dp))
                Text("Scan the group invite", style = MaterialTheme.typography.titleMedium)
            }
            FormCard("Steps") {
                StepRow(1, "Scan a member", if (scanned) "Invitation received." else "Scan the code on a member's phone, under Invite someone.", done = scanned, active = !scanned)
                StepRow(2, if (sent) "Request sent" else "Ask to join", if (sent) "The group shows in your chats as \"Waiting to be let in\"." else "Send your request to the group.", done = sent, active = scanned && !sent)
                if (join?.state == "invitation_received") ArrowButton("Ask to join", { model.sendJoinRequest(join.attempt) })
                StepRow(3, "Get let in", "The group's rules decide when. It then opens in your chats.", active = sent)
            }
            StatusNoteText(model.status, model.locked)
            HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
            Row(Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(RoundedCornerShape(14.dp))
                .clickable(role = Role.Button, onClick = { showCode = !showCode }).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(if (showCode) "Hide my code" else "Show my code instead", color = White, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                Icon(if (showCode) Icons.Default.ExpandLess else Icons.Default.ExpandMore, null, tint = Soft)
            }
            if (showCode) {
                Text("A member scans this code, then you scan theirs.", color = Soft, style = MaterialTheme.typography.bodySmall)
                PairingCodeView(code, model.locked)
            }
            Spacer(Modifier.height(24.dp))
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
