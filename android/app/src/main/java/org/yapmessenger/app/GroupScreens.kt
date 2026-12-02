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
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.runtime.saveable.rememberSaveable
import kotlinx.coroutines.launch
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics

/** A member is shown by a short form of its key: a group's records hold no names. */
internal fun memberLabel(key: String, me: String) = if (key == me) "You" else "Member ${key.take(8)}"

/** The group's name as its log says; until the first info arrives it is "New group". */
internal fun groupName(group: SecureGroup) = group.info.name ?: "New group"

/** Limits shown to the person; the engine enforces the same ones. */
private const val NameMax = 64
private const val DescriptionMax = 500

/** A text box in the app's own style. */
@Composable
private fun InfoField(label: String, value: String, onValue: (String) -> Unit, max: Int, singleLine: Boolean) {
    OutlinedTextField(
        value = value,
        onValueChange = { onValue(it.take(max)) },
        singleLine = singleLine,
        minLines = if (singleLine) 1 else 3,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        label = { Text(label, color = Soft) },
        supportingText = { Text("${value.toByteArray().size} of $max", color = Soft) },
        shape = RoundedCornerShape(16.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = White, unfocusedTextColor = White,
            focusedContainerColor = Color(0xFF111520), unfocusedContainerColor = Color(0xFF111520),
            focusedBorderColor = Lime, unfocusedBorderColor = Surface2, cursorColor = Lime
        )
    )
}

/** Picking a group picture: a launcher that hands back a JPEG within the small-attachment limit. */
@Composable
private fun rememberGroupPhotoPicker(onPicked: (ByteArray) -> Unit): () -> Unit {
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    val launcher = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) scope.launch {
            val jpeg = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { preparePhoto(context, uri) }
            if (jpeg != null) onPicked(jpeg)
        }
    }
    return { launcher.launch("image/*") }
}

private fun previewOf(jpeg: ByteArray?): androidx.compose.ui.graphics.ImageBitmap? =
    jpeg?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }

/** The name, description and picture fields, shared by making a group and editing one. */
@Composable
private fun InfoFields(
    name: String, onName: (String) -> Unit, description: String, onDescription: (String) -> Unit,
    picture: androidx.compose.ui.graphics.ImageBitmap?, pick: () -> Unit, clear: (() -> Unit)?
) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        YapAvatar(group = true, size = 112, photo = picture)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(pick, Modifier.heightIn(min = 48.dp)) { Text(if (picture == null) "Add a picture" else "Change picture") }
            if (picture != null && clear != null) TextButton(clear, Modifier.heightIn(min = 48.dp)) { Text("Remove picture") }
        }
    }
    InfoField("Group name", name, onName, NameMax, singleLine = true)
    InfoField("Description (optional)", description, onDescription, DescriptionMax, singleLine = false)
}

/**
 * Making a group. Only choices the engine really has: group scramble is a setting made once, here, and
 * shown before anyone joins. The collective option is not offered: it is a switch on a group that exists.
 */
@Composable
internal fun GroupCreateScreen(model: SecureModel, back: () -> Unit, invite: (String) -> Unit) {
    var scramble by remember { mutableStateOf(false) }
    var name by rememberSaveable { mutableStateOf("") }
    var description by rememberSaveable { mutableStateOf("") }
    var photo by remember { mutableStateOf<ByteArray?>(null) }
    val pick = rememberGroupPhotoPicker { photo = it }
    var myName by rememberSaveable { mutableStateOf(FriendlyName.make()) }
    // The group exists as soon as the engine says so; the next step is to invite the second founder.
    LaunchedEffect(model.createdGroup) { model.createdGroup?.let { model.createdGroup = null; invite(it) } }
    Column(Modifier.fillMaxSize()) {
        PageHeader("New group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            InfoFields(name, { name = it }, description, { description = it }, previewOf(photo), pick, { photo = null })
            if (model.snapshot.hideNames) {
                InfoField("Your name in this group", myName, { myName = it }, NameMax, singleLine = true)
                InfoNote("You are hiding your real name in groups, so this group gets its own name for you. Change it to anything you like.")
            }
            InfoNote("A group needs two people to start. After you create it, the next step shows a code: the second person scans yours and you scan theirs.")
            FormCard("Group scramble") {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "A member removed by a vote has this group wiped from their phone when it reaches them. Best effort only: it cannot be guaranteed. Everyone is told before joining. Only the SuperAdmin can change it later.",
                        color = Soft, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f).padding(end = 12.dp)
                    )
                    Switch(checked = scramble, onCheckedChange = { scramble = it })
                }
            }
            ArrowButton("Create group", { model.createGroup(scramble, name.trim(), description.trim(), photo, myName) }, enabled = !model.locked && name.isNotBlank() && (!model.snapshot.hideNames || myName.isNotBlank()))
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
        PageHeader("Invite to Group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                YapAvatar(group = true, size = 52, photo = group?.info?.photoHash?.let { model.groupImages[it] })
                Column(Modifier.padding(start = 14.dp)) {
                    Text(group?.let(::groupName) ?: "Group", color = White, style = MaterialTheme.typography.titleLarge)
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

/**
 * Joining a group, one step at a time (owner decision, 1 December 2026): scan the group invite; when the
 * invitation arrives, one button, "Ask to join"; once the request is sent, one message. Showing our own
 * code is a second choice, behind a link.
 */
@Composable
internal fun GroupJoinScreen(model: SecureModel, scan: () -> Unit, startNearby: () -> Unit, back: () -> Unit) {
    val code = rememberPairingCode(model, startNearby, joinGroup = true)
    var showCode by remember { mutableStateOf(false) }
    val join = model.snapshot.joins.firstOrNull { !it.inviter }
    val sent = join?.state == "request_sent"
    val invited = join?.state == "invitation_received"
    Column(Modifier.fillMaxSize().background(Ink)) {
        PageHeader("Join a group", back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            when {
                sent -> {
                    // Nothing else: the search for the other phone is over.
                    Text("Request sent. The group will appear in your chats once you're let in.", color = White, style = MaterialTheme.typography.titleMedium)
                    ArrowButton("Done", back, icon = Icons.Default.Check)
                }
                invited -> {
                    Text("You've been invited to a group.", color = White, style = MaterialTheme.typography.titleMedium)
                    ArrowButton("Ask to join", { model.sendJoinRequest(join!!.attempt) })
                }
                else -> {
                    if (model.snapshot.hideNames) {
                        LaunchedEffect(Unit) { if (model.joinGroupName.isBlank()) model.joinGroupName = FriendlyName.make() }
                        InfoField("Your name in this group", model.joinGroupName, { model.joinGroupName = it }, NameMax, singleLine = true)
                        InfoNote("You are hiding your real name in groups, so this group gets its own name for you. Change it to anything you like.")
                    }
                    Text("Someone who is already in the group has to scan you, or you scan them. Meet in person first.", color = Soft,
                        style = MaterialTheme.typography.bodyLarge)
                    Button(onClick = scan, enabled = !model.locked && code.offer != null && (!model.snapshot.hideNames || model.joinGroupName.isNotBlank()), modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
                        Icon(Icons.Outlined.QrCodeScanner, null, modifier = Modifier.size(20.dp)); Spacer(Modifier.width(8.dp))
                        Text("Scan the group invite", style = MaterialTheme.typography.titleMedium)
                    }
                    StatusNoteText(model.status, model.locked)
                    TextButton(onClick = { showCode = !showCode }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(if (showCode) "Hide my code" else "Show my code instead")
                    }
                    if (showCode) {
                        Text("A member scans this code, then you scan theirs.", color = Soft, style = MaterialTheme.typography.bodySmall)
                        PairingCodeView(code, model.locked)
                    }
                }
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
    group: SecureGroup?, model: SecureModel, back: () -> Unit, message: () -> Unit, invite: (String) -> Unit, edit: () -> Unit = {}
) {
    var all by remember { mutableStateOf(false) }
    var confirmLeave by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageHeader("Group details", back)
        if (group == null) {
            InfoNote("This group is not on this phone any more.")
            return@Column
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            YapAvatar(group = true, size = 112, photo = group.info.photoHash?.let { model.groupImages[it] })
            Text(groupName(group), style = MaterialTheme.typography.headlineLarge, color = White)
            if (group.info.description.isNotBlank()) Text(group.info.description, color = Soft, style = MaterialTheme.typography.bodyLarge)
            Text(
                "${group.members} members" + if (group.collective) " · Collective" else "",
                color = Soft, style = MaterialTheme.typography.bodyLarge
            )
            ArrowButton("Message", message, icon = Icons.Default.ChatBubbleOutline)
            if (group.member) YourNameInGroup(group, model)
            if (group.member && group.canEditInfo) ArrowButton("Edit", edit, icon = Icons.Default.Edit)
            if (group.member) ArrowButton("Invite someone", { invite(group.id) }, icon = Icons.Default.PersonAdd)
            else InfoNote("You are not a member of this group now. You cannot read or send new messages.")
            if (group.member && group.requests.isNotEmpty()) FormCard("Asking to join") {
                group.requests.forEachIndexed { index, request ->
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                        Text(if (request.mine) "Someone you brought" else "Someone asking to join", color = White, style = MaterialTheme.typography.titleMedium)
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
                        Text("Remove ${group.nameOf(removal.target)}?", color = White, style = MaterialTheme.typography.titleMedium)
                        Text("${removal.supporters} of ${removal.threshold} votes needed", color = Soft, style = MaterialTheme.typography.bodyMedium)
                        if (!removal.voted && removal.target != group.me) {
                            TextButton({ model.voteRemoval(group.id, removal.proposal) }, Modifier.heightIn(min = 48.dp)) { Text("Vote to remove") }
                        }
                    }
                }
            }
            GroupSettingsSection(group,
                change = { model.changeSettings(group.id, it) }, propose = { model.proposeSettings(group.id, it) }, vote = { model.voteSettings(group.id, it) })
            val people = group.people
            FormCard(if (all) "All ${people.size} members" else "Members") {
                (if (all) people else people.take(4)).forEachIndexed { index, person ->
                    val key = person.key
                    if (index > 0) HorizontalDivider(color = Surface2)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        YapAvatar(person.name, size = 40)
                        Column(Modifier.weight(1f).padding(start = 14.dp)) {
                            Text(person.name, color = White, style = MaterialTheme.typography.titleMedium)
                            when (person.role) {
                                "superadmin" -> Text("SuperAdmin", color = Lime, style = MaterialTheme.typography.labelMedium)
                                "admin" -> Text("Admin", color = Lime, style = MaterialTheme.typography.labelMedium)
                            }
                            if (group.member && person.canMakeAdmin) TextButton({ model.setAdmin(group.id, key, true) }, Modifier.heightIn(min = 48.dp)) { Text("Make admin") }
                            if (group.member && person.canRemoveAdmin) TextButton({ model.setAdmin(group.id, key, false) }, Modifier.heightIn(min = 48.dp)) { Text("Remove admin") }
                        }
                        val open = group.removals.any { it.target == key }
                        if (group.member && key != group.me && !open) {
                            TextButton({ model.proposeRemoval(group.id, key) }, Modifier.heightIn(min = 48.dp)) { Text("Propose removal") }
                        }
                    }
                }
                if (people.size > 4) {
                    TextButton(onClick = { all = !all }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text(if (all) "Show fewer" else "View all ${people.size}")
                    }
                }
            }
            if (group.member) {
                OutlinedButton({ confirmClear = true }, Modifier.fillMaxWidth().heightIn(min = 56.dp)) { Text("Clear this chat") }
                InlineNote("Removes this group's messages from this phone only. Nothing is sent and the other members keep theirs.")
                TextButton({ confirmLeave = true }, Modifier.heightIn(min = 48.dp)) { Text("Leave group", color = Coral) }
            } else {
                TextButton({ model.leaveGroupHere(group.id); back() }, Modifier.heightIn(min = 48.dp)) { Text("Remove from this phone") }
            }
            Spacer(Modifier.height(24.dp))
        }
        if (confirmClear) AlertDialog(
            onDismissRequest = { confirmClear = false },
            title = { Text("Clear this chat?") },
            text = { Text("This removes the group's messages from this phone only. You stay in the group and nobody is told.") },
            confirmButton = { TextButton({ confirmClear = false; model.clearGroupChat(group.id) }) { Text("Clear chat") } },
            dismissButton = { TextButton({ confirmClear = false }) { Text("Cancel") } }
        )
        if (confirmLeave) AlertDialog(
            onDismissRequest = { confirmLeave = false },
            title = { Text("Leave this group?") },
            text = { Text("You will stop receiving its messages. The others drop you without a vote and change the group keys, so you cannot read what is sent after.") },
            confirmButton = { TextButton({ confirmLeave = false; model.leaveGroup(group.id) }) { Text("Leave") } },
            dismissButton = { TextButton({ confirmLeave = false }) { Text("Stay") } }
        )
    }
}

/** Editing the name, description and picture. Only shown to those who may (the engine checks too). */
@Composable
internal fun EditGroupScreen(group: SecureGroup?, model: SecureModel, back: () -> Unit) {
    var name by rememberSaveable(group?.id) { mutableStateOf(group?.info?.name.orEmpty()) }
    var description by rememberSaveable(group?.id) { mutableStateOf(group?.info?.description.orEmpty()) }
    var newPhoto by remember { mutableStateOf<ByteArray?>(null) }
    var removed by remember { mutableStateOf(false) }
    val pick = rememberGroupPhotoPicker { newPhoto = it; removed = false }
    Column(Modifier.fillMaxSize()) {
        PageHeader("Edit group", back)
        if (group == null || !group.canEditInfo) {
            InfoNote("You cannot edit this group.")
            return@Column
        }
        val shown = previewOf(newPhoto) ?: if (removed) null else group.info.photoHash?.let { model.groupImages[it] }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            InfoFields(name, { name = it }, description, { description = it }, shown, pick, { newPhoto = null; removed = true })
            if (group.info.photoHash != null && !group.info.photoHave && newPhoto == null && !removed) {
                InfoNote("This group's picture has not reached this phone yet.")
            }
            InfoNote(if (group.collective) "Everyone in a collective can edit this. Members see the change in the chat." else "Admins can edit this. Members see the change in the chat.")
            ArrowButton("Save", {
                model.setGroupInfo(group.id, name.trim(), description.trim(), newPhoto, removed)
                back()
            }, enabled = !model.locked && name.isNotBlank())
            Spacer(Modifier.height(24.dp))
        }
    }
}

/** This person's own name in the group, as the group shows it, with a way to change it. */
@Composable
private fun YourNameInGroup(group: SecureGroup, model: SecureModel) {
    var editing by remember { mutableStateOf(false) }
    var draft by remember(group.myName) { mutableStateOf(group.myName.orEmpty()) }
    val shown = group.people.firstOrNull { it.me }
    FormCard("Your name in this group") {
        if (!editing) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    group.myName ?: if (model.snapshot.hideNames) "No name chosen yet" else "Your screen name",
                    color = White, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f)
                )
                TextButton({ draft = group.myName ?: ""; editing = true }, Modifier.heightIn(min = 48.dp)) { Text("Edit") }
            }
            if (shown != null && group.myName == null && !model.snapshot.hideNames) {
                Text("Members who are not your friends see your screen name.", color = Soft, style = MaterialTheme.typography.bodySmall)
            }
        } else {
            InfoField("Your name in this group", draft, { draft = it }, NameMax, singleLine = true)
            Row {
                TextButton({ editing = false }, Modifier.heightIn(min = 48.dp)) { Text("Cancel") }
                TextButton({ model.setGroupName(group.id, draft.trim()); editing = false }, Modifier.heightIn(min = 48.dp), enabled = draft.isNotBlank()) { Text("Save") }
            }
        }
    }
}
