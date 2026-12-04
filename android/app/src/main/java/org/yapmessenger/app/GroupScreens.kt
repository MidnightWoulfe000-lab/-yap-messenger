package org.yapmessenger.app

import android.content.res.Configuration
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.automirrored.outlined.ExitToApp
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import androidx.compose.ui.draw.scale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material.icons.outlined.QrCode2

/** A member is shown by a short form of its key: a group's records hold no names. */
internal fun memberLabel(key: String, me: String) = if (key == me) "You" else "Member ${key.take(8)}"

/** The group's name as its log says; until the first info arrives it is "New group". */
internal fun groupName(group: SecureGroup) = group.info.name ?: "New group"

/** Limits shown to the person; the engine enforces the same ones. */
private const val NameMax = 64
private const val DescriptionMax = 500

/** A text box styled for Light & Dark sheet surfaces. */
@Composable
private fun InfoField(label: String, value: String, onValue: (String) -> Unit, max: Int, singleLine: Boolean) {
    OutlinedTextField(
        value = value,
        onValueChange = { onValue(it.take(max)) },
        singleLine = singleLine,
        minLines = if (singleLine) 1 else 3,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        label = { Text(label, color = YapSheetPalette.SheetMuted) },
        supportingText = { Text("${value.toByteArray().size} of $max", color = YapSheetPalette.SheetMuted) },
        shape = RoundedCornerShape(16.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = YapSheetPalette.SheetInk,
            unfocusedTextColor = YapSheetPalette.SheetInk,
            focusedContainerColor = YapSheetPalette.SheetSurface,
            unfocusedContainerColor = YapSheetPalette.SheetSurface,
            focusedBorderColor = YapSheetPalette.PillActiveText,
            unfocusedBorderColor = YapSheetPalette.SheetBorder,
            cursorColor = YapSheetPalette.PillActiveText
        )
    )
}

/** Picking a group picture: a launcher that hands back a JPEG within the small-attachment limit. */
@Composable
private fun rememberGroupPhotoPicker(onPicked: (ByteArray) -> Unit): () -> Unit {
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    val launcher = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) scope.launch {
            val jpeg = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { preparePhoto(context, uri) }
            if (jpeg != null) onPicked(jpeg)
        }
    }
    return { launcher.launch("image/*") }
}

private fun previewOf(jpeg: ByteArray?): ImageBitmap? =
    jpeg?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }

/** The name, description and picture fields, shared by making a group and editing one. */
@Composable
private fun InfoFields(
    name: String, onName: (String) -> Unit, description: String, onDescription: (String) -> Unit,
    picture: ImageBitmap?, pick: () -> Unit, clear: (() -> Unit)?
) {
    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        YapAvatar(group = true, size = 96, photo = picture)
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            TextButton(pick, Modifier.heightIn(min = 48.dp)) {
                Text(
                    if (picture == null) "Add a picture" else "Change picture",
                    color = YapSheetPalette.PillActiveText,
                    fontWeight = FontWeight.SemiBold
                )
            }
            if (picture != null && clear != null) {
                TextButton(clear, Modifier.heightIn(min = 48.dp)) {
                    Text("Remove picture", color = YapSheetPalette.SheetMuted)
                }
            }
        }
    }
    InfoField("Group name", name, onName, NameMax, singleLine = true)
    InfoField("Description (optional)", description, onDescription, DescriptionMax, singleLine = false)
}

/**
 * Making a group. Only choices the engine really has. A normal group has no group scramble, and the
 * collective option is not offered here: it is a switch on a group that exists (owner, 2 December 2026).
 */
@Composable
internal fun GroupCreateScreen(model: SecureModel, back: () -> Unit, invite: (String) -> Unit) {
    GroupCreateContent(
        hideNames = model.snapshot.hideNames,
        locked = model.locked,
        createdGroup = model.createdGroup,
        onClearCreatedGroup = { model.createdGroup = null },
        status = model.status,
        onCreateGroup = { name, description, photo, myName -> model.createGroup(false, name, description, photo, myName) },
        back = back,
        invite = invite
    )
}

@Composable
internal fun GroupCreateContent(
    hideNames: Boolean,
    locked: Boolean,
    createdGroup: String?,
    onClearCreatedGroup: () -> Unit,
    status: String = "",
    onCreateGroup: (name: String, description: String, photo: ByteArray?, myName: String) -> Unit,
    back: () -> Unit,
    invite: (String) -> Unit
) {
    var name by rememberSaveable { mutableStateOf("") }
    var description by rememberSaveable { mutableStateOf("") }
    var photo by remember { mutableStateOf<ByteArray?>(null) }
    val pick = rememberGroupPhotoPicker { photo = it }
    var myName by rememberSaveable { mutableStateOf(FriendlyName.make()) }
    // The status line when Create was pressed; null until then.
    var asked by remember { mutableStateOf<String?>(null) }
    // If the same message comes back twice the status does not change, so after a few seconds
    // the button comes back and the last message is shown anyway.
    var waited by remember { mutableStateOf(false) }
    var tries by remember { mutableStateOf(0) }
    LaunchedEffect(tries) { if (tries > 0) { kotlinx.coroutines.delay(4000); waited = true } }
    val creating = asked != null && status == asked && !waited
    // The group exists as soon as the engine says so; the next step is to invite the second founder.
    LaunchedEffect(createdGroup) { createdGroup?.let { asked = null; onClearCreatedGroup(); invite(it) } }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("New group", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                InfoFields(name, { name = it }, description, { description = it }, previewOf(photo), pick, { photo = null })
                if (hideNames) {
                    InfoField("Your name in this group", myName, { myName = it }, NameMax, singleLine = true)
                    YapSheetInfoBanner("You are hiding your real name in groups, so this group gets its own name for you. Change it to anything you like.")
                }
                YapSheetInfoBanner("A group needs two people to start. After you create it, hold your phone against the second person's phone, or use a QR code if a phone has no NFC.")
                // The engine's answer arrives as the status line; while waiting, a changed status is
                // the reason the group was not made, so it is shown here rather than lost.
                if (asked != null && !creating && status.isNotBlank()) Text(
                    "Couldn't create the group: $status",
                    color = YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Coral.copy(alpha = 0.16f)).padding(12.dp)
                )
                Spacer(Modifier.height(4.dp))
                YapSheetPrimaryButton(
                    label = if (creating) "Creating…" else "Create group",
                    onClick = { asked = status; waited = false; tries++; onCreateGroup(name.trim(), description.trim(), photo, myName) },
                    enabled = !locked && name.isNotBlank() && (!hideNames || myName.isNotBlank()) && !creating
                )
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** One step of a flow: a number, a tick once done, or a spinner while it waits on someone else. */
@Composable
private fun StepRow(number: Int, title: String, detail: String, done: Boolean = false, waiting: Boolean = false, active: Boolean = true) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
        Box(
            Modifier.size(28.dp)
                .clip(CircleShape)
                .background(if (done) YapSheetPalette.PillActiveBg else YapSheetPalette.SheetWhite),
            contentAlignment = Alignment.Center
        ) {
            when {
                done -> Icon(Icons.Default.CheckCircle, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(22.dp))
                waiting -> CircularProgressIndicator(Modifier.size(18.dp), color = YapSheetPalette.PillActiveText, strokeWidth = 2.dp)
                else -> Text("$number", color = if (active) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.titleSmall)
            }
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = if (active || done || waiting) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.titleSmall)
            Text(detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/**
 * Inviting someone into a group with one hold (owner decision, 4 December 2026): both phones read each other's code, as
 * friends do, then the newcomer's phone asks to join and a popup asks the admin to let them in. The scans are the same
 * two the reviewed protocol needs (the engine takes them in either order); only the waiting between them is gone.
 */
@Composable
internal fun GroupInviteScreen(
    group: SecureGroup?,
    groupPhoto: ImageBitmap?,
    code: PairingCode,
    locked: Boolean,
    received: Boolean,
    status: String,
    scan: () -> Unit,
    tapRead: (String) -> Unit,
    onLetIn: (String) -> Unit,
    back: () -> Unit,
    requester: String? = null
) {
    val nfc = rememberNfcState()
    val context = androidx.compose.ui.platform.LocalContext.current
    var gotTap by remember { mutableStateOf(false) }
    // Only a request that arrives during this visit gets the popup; older ones stay in the group's details.
    val earlier = remember { group?.requests.orEmpty().map { it.proposal }.toSet() }
    val request = group?.requests?.firstOrNull { it.mine && it.proposal !in earlier }
    var answered by remember { mutableStateOf(setOf<String>()) }
    val phase = when {
        received || request != null -> InvitePhase.Received
        gotTap || code.heldHere -> InvitePhase.Connecting
        else -> InvitePhase.Tap
    }
    val tracker = rememberTapTracker(phase, waiting = phase == InvitePhase.Tap)
    NfcPairingSession(
        serve = if (phase != InvitePhase.Received && !code.stale) code.offer?.qr else null,
        reading = phase != InvitePhase.Received && !gotTap,
        onResult = { if (it is NfcRead.Got) { gotTap = true; tapRead(it.text) } else tracker.onResult(it) }
    )
    StepBuzz(phase.ordinal)
    GroupInviteContent(
        phase = phase,
        nfc = nfc,
        onRestart = { gotTap = false; code.newCode() },
        problem = currentTapProblem(nfc, tracker.read, tracker.timedOut),
        openNfcSettings = { openNfcSettings(context) },
        group = group,
        groupPhoto = groupPhoto,
        code = code,
        locked = locked,
        status = status,
        scan = scan,
        back = back,
        requester = requester
    )
    if (request != null && request.proposal !in answered) {
        LetInDialog(
            group = group?.let(::groupName) ?: "the group",
            name = requester,
            groupPhoto = groupPhoto,
            onLetIn = { answered = answered + request.proposal; onLetIn(request.proposal) },
            onNotNow = { answered = answered + request.proposal }
        )
    }
}

@Composable
internal fun GroupInviteContent(
    phase: InvitePhase = InvitePhase.Tap,
    nfc: NfcState = NfcState.None,
    onRestart: () -> Unit = {},
    problem: TapProblem? = null,
    openNfcSettings: () -> Unit = {},
    group: SecureGroup?,
    groupPhoto: ImageBitmap?,
    code: PairingCode,
    locked: Boolean,
    status: String,
    scan: () -> Unit,
    back: () -> Unit,
    requester: String? = null
) {
    // With NFC the page is the tap; the QR code waits behind one link. Without NFC the QR code is the page.
    val tapMain = nfc != NfcState.None
    var showQr by rememberSaveable { mutableStateOf(false) }
    val received = phase == InvitePhase.Received
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Invite to Group", back) {
            if (group != null) {
                Box(
                    Modifier.padding(end = 12.dp)
                        .clip(RoundedCornerShape(50))
                        .background(YapSheetPalette.StageCard)
                        .border(1.dp, YapSheetPalette.StageBorder, RoundedCornerShape(50))
                        .padding(horizontal = 10.dp, vertical = 5.dp)
                ) {
                    Text(
                        "${group.members} member" + if (group.members == 1) "" else "s",
                        color = YapSheetPalette.StageMuted,
                        style = MaterialTheme.typography.labelSmall
                    )
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            YapAvatar(group = true, size = 44, photo = groupPhoto)
            Column(Modifier.padding(start = 12.dp)) {
                Text(group?.let(::groupName) ?: "Group", color = YapSheetPalette.StageText, style = MaterialTheme.typography.titleMedium)
                Text(
                    if (received) "Join request received" else "Invite someone in person",
                    color = if (received) Lime else YapSheetPalette.StageMuted,
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                val who = requester?.trim()?.takeIf { it.isNotEmpty() }
                when (phase) {
                    InvitePhase.Received -> {
                        TapChecklist(listOf("Got their code" to CheckState.Done, "${who?.let { "$it's" } ?: "Their"} join request is in" to CheckState.Done))
                        Text(
                            "The group's rules decide when they are let in. You can see the request under the group's details.",
                            color = YapSheetPalette.SheetMuted,
                            style = MaterialTheme.typography.bodyMedium
                        )
                    }
                    InvitePhase.Connecting -> {
                        LinkingStage("Them")
                        TapTitle("Linking up…", "You can move the phones apart now. This can take a few seconds.")
                        TapChecklist(listOf("Got their code" to CheckState.Done, "Waiting for their join request" to CheckState.Now))
                        StartAgain(onRestart)
                    }
                    InvitePhase.Tap -> if (tapMain) TapHero("Newcomer", "Their phone should be on Join a group. You'll get to say yes before they're let in.", problem, nfc, openNfcSettings)
                }
                if (!received && (!tapMain || showQr)) {
                    Text(
                        "This code invites the person into this group, not just as a friend. You scan their code and they scan yours.",
                        color = YapSheetPalette.SheetInk,
                        style = MaterialTheme.typography.bodyMedium
                    )
                    PairingCodeView(code, locked, onDarkStage = false)
                    YapSheetPrimaryButton(
                        label = "Scan their code",
                        icon = Icons.Outlined.QrCodeScanner,
                        enabled = !locked && code.offer != null,
                        onClick = scan
                    )
                    FormCard { StepRow(1, "Waiting for them to scan", "Keep both phones close while they connect.", waiting = true) }
                }
                StatusNoteText(status, locked)
                if (received) YapSheetPrimaryButton("Done", back, icon = Icons.Default.Check)
                else if (tapMain && phase == InvitePhase.Tap) QrLink(showQr) { showQr = !showQr }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/**
 * Joining a group with one hold (owner decision, 4 December 2026): both phones read each other's code, the invitation
 * arrives over the nearby link, and this phone asks to join by itself. The group's own rules then decide.
 */
@Composable
internal fun GroupJoinScreen(
    code: PairingCode,
    locked: Boolean,
    hideNames: Boolean,
    joinGroupName: String,
    onJoinGroupName: (String) -> Unit,
    join: GroupJoinView?,
    status: String,
    scan: () -> Unit,
    onSendJoinRequest: (String) -> Unit,
    tapRead: (String) -> Unit,
    back: () -> Unit
) {
    val nfc = rememberNfcState()
    val context = androidx.compose.ui.platform.LocalContext.current
    var gotTap by remember { mutableStateOf(false) }
    val invited = join?.state == "invitation_received"
    val sent = join?.state == "request_sent"
    val phase = when {
        sent || invited -> JoinPhase.Sent
        gotTap || code.heldHere -> JoinPhase.Connecting
        else -> JoinPhase.Tap
    }
    // The tap was the person saying "I want to join": ask straight away, once per attempt.
    var asked by remember { mutableStateOf(setOf<String>()) }
    val canAsk = !hideNames || joinGroupName.isNotBlank()
    LaunchedEffect(join?.attempt, invited, canAsk) {
        val attempt = join?.attempt
        if (invited && canAsk && attempt != null && attempt !in asked) { asked = asked + attempt; onSendJoinRequest(attempt) }
    }
    val tracker = rememberTapTracker(phase, waiting = phase == JoinPhase.Tap)
    NfcPairingSession(
        serve = if (phase != JoinPhase.Sent && !code.stale) code.offer?.qr else null,
        reading = phase != JoinPhase.Sent && !gotTap,
        onResult = { if (it is NfcRead.Got) { gotTap = true; tapRead(it.text) } else tracker.onResult(it) }
    )
    StepBuzz(phase.ordinal)
    GroupJoinContent(
        phase = phase,
        nfc = nfc,
        onRestart = { gotTap = false; code.newCode() },
        problem = currentTapProblem(nfc, tracker.read, tracker.timedOut),
        openNfcSettings = { openNfcSettings(context) },
        code = code,
        locked = locked,
        hideNames = hideNames,
        joinGroupName = joinGroupName,
        onJoinGroupName = onJoinGroupName,
        join = join,
        status = status,
        scan = scan,
        onSendJoinRequest = onSendJoinRequest,
        back = back
    )
}

@Composable
internal fun GroupJoinContent(
    phase: JoinPhase = JoinPhase.Tap,
    nfc: NfcState = NfcState.None,
    onRestart: () -> Unit = {},
    problem: TapProblem? = null,
    openNfcSettings: () -> Unit = {},
    code: PairingCode,
    locked: Boolean,
    hideNames: Boolean,
    joinGroupName: String,
    onJoinGroupName: (String) -> Unit,
    join: GroupJoinView?,
    status: String,
    scan: () -> Unit,
    onSendJoinRequest: (String) -> Unit,
    back: () -> Unit
) {
    val tapMain = nfc != NfcState.None
    var showQr by rememberSaveable { mutableStateOf(false) }
    val sent = join?.state == "request_sent"
    val invited = join?.state == "invitation_received"
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Join a group", back)
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                when {
                    sent -> {
                        RequestSentStage()
                        TapTitle("Request sent", "The group shows up in your chats once they let you in. You can leave this screen.")
                        TapChecklist(listOf(
                            "Got the invitation" to CheckState.Done,
                            "Asked to join" to CheckState.Done,
                            "Waiting for them to let you in" to CheckState.Now
                        ))
                        YapSheetPrimaryButton("Done", back, icon = Icons.Default.Check)
                    }
                    invited -> {
                        if (hideNames && joinGroupName.isBlank()) {
                            TapChecklist(listOf("Got the invitation" to CheckState.Done))
                            InfoField("Your name in this group", joinGroupName, onJoinGroupName, NameMax, singleLine = true)
                            YapSheetPrimaryButton("Ask to join", { onSendJoinRequest(join!!.attempt) })
                        } else {
                            LinkingStage("Inviter")
                            TapChecklist(listOf("Got the invitation" to CheckState.Done, "Asking to join…" to CheckState.Now))
                        }
                    }
                    phase == JoinPhase.Connecting -> {
                        LinkingStage("Inviter")
                        TapTitle("Linking up…", "You can move the phones apart now. This can take a few seconds.")
                        TapChecklist(listOf("Got their code" to CheckState.Done, "Waiting for the invitation" to CheckState.Now))
                        StartAgain(onRestart)
                    }
                    else -> {
                        if (hideNames) {
                            InfoField("Your name in this group", joinGroupName, onJoinGroupName, NameMax, singleLine = true)
                            YapSheetInfoBanner("You are hiding your real name in groups, so this group gets its own name for you. Change it to anything you like.")
                        }
                        if (tapMain) TapHero("Inviter", "Their phone should be on Invite to Group. Your request goes to them by itself.", problem, nfc, openNfcSettings)
                        if (!tapMain || showQr) {
                            Text(
                                "Meet someone who is already in the group in person. They scan your code and you scan their group invite.",
                                color = YapSheetPalette.SheetInk,
                                style = MaterialTheme.typography.bodyLarge
                            )
                            PairingCodeView(code, locked, onDarkStage = false)
                            YapSheetPrimaryButton(
                                label = "Scan the group invite",
                                icon = Icons.Outlined.QrCodeScanner,
                                enabled = !locked && code.offer != null && (!hideNames || joinGroupName.isNotBlank()),
                                onClick = scan
                            )
                        }
                        StatusNoteText(status, locked)
                        if (tapMain) QrLink(showQr) { showQr = !showQr }
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** The swinging phones, "Hold phones back to back", one line of help, and what went wrong if anything did. */
@Composable
internal fun TapHero(otherLabel: String, detail: String, problem: TapProblem?, nfc: NfcState, openNfcSettings: () -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        TapStage(otherLabel)
        TapHeadline()
        Text(detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium,
            textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
        if (problem != null) TapProblemCard(problem, openNfcSettings)
        else if (nfc == NfcState.On) TapReady()
    }
}

/** The small "No NFC? Use a QR code" link, or the way back from it. */
@Composable
private fun QrLink(open: Boolean, toggle: () -> Unit) {
    TextButton(onClick = toggle, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
        Icon(Icons.Outlined.QrCode2, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(6.dp))
        Text(if (open) "Hide the QR code" else "No NFC? Use a QR code", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
    }
}


/**
 * Group details from real data only. Members have no names in a group's records, so each is shown by a
 * short form of its member key; "You" marks this phone. Open removal votes and join requests are the
 * engine's own lists. Nothing is invented: no pictures, no counts the log does not give.
 */
@Composable
internal fun RealGroupDetailsScreen(
    group: SecureGroup?, model: SecureModel, back: () -> Unit, message: () -> Unit, invite: (String) -> Unit, edit: () -> Unit = {}, openSettings: () -> Unit = {}
) {
    RealGroupDetailsContent(
        group = group,
        groupPhoto = group?.info?.photoHash?.let { model.groupImages[it] },
        hideNames = model.snapshot.hideNames,
        messages = group?.let { model.snapshot.groupChats[it.id].orEmpty() }.orEmpty(),
        images = model.images,
        back = back,
        message = message,
        invite = invite,
        edit = edit,
        openSettings = openSettings,
        onApproveJoin = { proposal -> group?.let { model.approveJoin(it.id, proposal) } },
        onAdmitJoin = { proposal -> group?.let { model.admitJoin(it.id, proposal) } },
        onVoteRemoval = { proposal -> group?.let { model.voteRemoval(it.id, proposal) } },
        onProposeRemoval = { key -> group?.let { model.proposeRemoval(it.id, key) } },
        onSetAdmin = { key, admin -> group?.let { model.setAdmin(it.id, key, admin) } },
        friendRequests = model.snapshot.friendRequests,
        onAddFriend = { key -> group?.let { model.requestFriend(it.id, key) } },
        onAcceptFriend = model::acceptFriend,
        onChangeSettings = { obj -> group?.let { model.changeSettings(it.id, obj) } },
        onProposeSettings = { obj -> group?.let { model.proposeSettings(it.id, obj) } },
        onVoteSettings = { proposal -> group?.let { model.voteSettings(it.id, proposal) } },
        onSetGroupName = { name -> group?.let { model.setGroupName(it.id, name) } },
        onClearGroupChat = { group?.let { model.clearGroupChat(it.id) } },
        onLeaveGroup = { group?.let { model.leaveGroup(it.id) } },
        onLeaveGroupHere = { group?.let { model.leaveGroupHere(it.id) } }
    )
}

@Composable
internal fun RealGroupDetailsContent(
    group: SecureGroup?,
    groupPhoto: ImageBitmap?,
    hideNames: Boolean,
    messages: List<ChatMessage>,
    images: Map<String, ImageBitmap>,
    back: () -> Unit,
    message: () -> Unit,
    invite: (String) -> Unit,
    edit: () -> Unit = {},
    openSettings: () -> Unit = {},
    onApproveJoin: (String) -> Unit = {},
    onAdmitJoin: (String) -> Unit = {},
    onVoteRemoval: (String) -> Unit = {},
    onProposeRemoval: (String) -> Unit = {},
    onSetAdmin: (String, Boolean) -> Unit = { _, _ -> },
    friendRequests: List<FriendRequestView> = emptyList(),
    onAddFriend: (String) -> Unit = {},
    onAcceptFriend: (String) -> Unit = {},
    onChangeSettings: (org.json.JSONObject) -> Unit = {},
    onProposeSettings: (org.json.JSONObject) -> Unit = {},
    onVoteSettings: (String) -> Unit = {},
    onSetGroupName: (String) -> Unit = {},
    onClearGroupChat: () -> Unit = {},
    onLeaveGroup: () -> Unit = {},
    onLeaveGroupHere: () -> Unit = {}
) {
    var all by remember { mutableStateOf(false) }
    var confirmLeave by remember { mutableStateOf(false) }
    var confirmClear by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Group details", back)
        if (group == null) {
            YapSheetSurface(rise = true) {
                Box(Modifier.padding(22.dp)) {
                    YapSheetInfoBanner("This group is not on this phone any more.")
                }
            }
            return@Column
        }
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 14.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            YapAvatar(group = true, size = 80, photo = groupPhoto)
            Spacer(Modifier.height(8.dp))
            Text(groupName(group), style = MaterialTheme.typography.headlineMedium, color = YapSheetPalette.StageText)
            if (group.info.description.isNotBlank()) {
                Spacer(Modifier.height(2.dp))
                Text(group.info.description, color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodyMedium)
            }
            Text(
                "${group.members} members" + if (group.collective) " · Collective" else "",
                color = YapSheetPalette.StageMuted,
                style = MaterialTheme.typography.bodySmall
            )
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                YapRoundAction(Icons.Default.ChatBubbleOutline, "Message", primary = true, modifier = Modifier.width(92.dp), onClick = message)
                if (group.member) {
                    YapRoundAction(Icons.Default.PersonAdd, "Invite", modifier = Modifier.width(92.dp), onClick = { invite(group.id) })
                }
                if (group.member && group.canEditInfo) {
                    YapRoundAction(Icons.Default.Edit, "Edit", modifier = Modifier.width(92.dp), onClick = edit)
                }
            }
        }
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                if (!group.member) {
                    YapSheetInfoBanner("You are not a member of this group now. You cannot read or send new messages.")
                }
                // Only with "Hide my real name in groups" on: while it is off the group always gets the screen name, so there is nothing to choose.
                if (group.member && hideNames) YourNameInGroup(group, hideNames, onSetGroupName)
                if (group.member && group.requests.isNotEmpty()) FormCard("Asking to join") {
                    group.requests.forEachIndexed { index, request ->
                        if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                            Text(
                                if (request.mine) "Someone you brought" else "Someone asking to join",
                                color = YapSheetPalette.SheetInk,
                                style = MaterialTheme.typography.titleMedium
                            )
                            Text(
                                "${request.approvals} approval" + (if (request.approvals == 1) "" else "s") +
                                    if (request.mine) " · you brought them" else "",
                                color = YapSheetPalette.SheetMuted,
                                style = MaterialTheme.typography.bodyMedium
                            )
                            Row {
                                if (!request.approvedByMe && !request.mine) {
                                    TextButton({ onApproveJoin(request.proposal) }, Modifier.heightIn(min = 48.dp)) {
                                        Text("Approve", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                                if (request.mine) {
                                    TextButton({ onAdmitJoin(request.proposal) }, Modifier.heightIn(min = 48.dp)) {
                                        Text("Let in", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                            }
                        }
                    }
                }
                if (group.member && group.removals.isNotEmpty()) FormCard("Removal votes") {
                    group.removals.forEachIndexed { index, removal ->
                        if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        Column(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                            Text("Remove ${group.nameOf(removal.target)}?", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                            Text("${removal.supporters} of ${removal.threshold} votes needed", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                            if (!removal.voted && removal.target != group.me) {
                                TextButton({ onVoteRemoval(removal.proposal) }, Modifier.heightIn(min = 48.dp)) {
                                    Text("Vote to remove", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }
                    }
                }
                val people = group.people
                FormCard(if (all) "All ${people.size} members" else "Members") {
                    (if (all) people else people.take(4)).forEachIndexed { index, person ->
                        val key = person.key
                        if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            YapAvatar(person.name, size = 40)
                            Column(Modifier.weight(1f).padding(start = 14.dp)) {
                                Text(person.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                                when (person.role) {
                                    "superadmin" -> Text("SuperAdmin", color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.labelMedium)
                                    "admin" -> Text("Admin", color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.labelMedium)
                                }
                                if (group.member && person.canMakeAdmin) TextButton({ onSetAdmin(key, true) }, Modifier.heightIn(min = 48.dp)) {
                                    Text("Make admin", color = YapSheetPalette.PillActiveText)
                                }
                                if (group.member && person.canRemoveAdmin) TextButton({ onSetAdmin(key, false) }, Modifier.heightIn(min = 48.dp)) {
                                    Text("Remove admin", color = YapSheetPalette.SheetMuted)
                                }
                                if (!person.me && group.member) FriendLine(person, friendRequests, onAdd = { onAddFriend(key) }, onAccept = onAcceptFriend)
                            }
                            val open = group.removals.any { it.target == key }
                            if (group.member && key != group.me && !open) {
                                TextButton({ onProposeRemoval(key) }, Modifier.heightIn(min = 48.dp)) {
                                    Text("Propose removal", color = YapSheetPalette.SheetDanger)
                                }
                            }
                        }
                    }
                    if (people.size > 4) {
                        TextButton(onClick = { all = !all }, modifier = Modifier.heightIn(min = 48.dp)) {
                            Text(if (all) "Show fewer" else "View all ${people.size}", color = YapSheetPalette.PillActiveText)
                        }
                    }
                }
                YapListCard {
                    MediaAndFilesRow(messages, images)
                    if (group.member) {
                        YapCardDivider()
                        YapSheetActionRow(
                            title = "Group settings",
                            subtitle = groupSettingsSummary(group.settings),
                            icon = Icons.Outlined.Settings,
                            onClick = openSettings
                        )
                    }
                }
                if (group.member) {
                    YapListCard {
                        YapSheetActionRow(
                            title = "Clear this chat",
                            subtitle = "Removes this group's messages from this phone only. Nothing is sent and the other members keep theirs.",
                            icon = Icons.Outlined.DeleteSweep,
                            trailing = {},
                            onClick = { confirmClear = true }
                        )
                        YapCardDivider()
                        YapSheetActionRow(
                            title = "Leave group",
                            subtitle = "You stop receiving its messages.",
                            icon = Icons.AutoMirrored.Outlined.ExitToApp,
                            iconTint = YapSheetPalette.SheetDanger,
                            titleColor = YapSheetPalette.SheetDanger,
                            trailing = {},
                            onClick = { confirmLeave = true }
                        )
                    }
                } else {
                    YapSheetSecondaryButton("Remove from this phone", onClick = { onLeaveGroupHere(); back() })
                }
                Spacer(Modifier.height(24.dp))
            }
        }
        if (confirmClear) AlertDialog(
            onDismissRequest = { confirmClear = false },
            containerColor = YapSheetPalette.SheetWhite,
            titleContentColor = YapSheetPalette.SheetInk,
            textContentColor = YapSheetPalette.SheetMuted,
            title = { Text("Clear this chat?") },
            text = { Text("This removes the group's messages from this phone only. You stay in the group and nobody is told.") },
            confirmButton = {
                TextButton({ confirmClear = false; onClearGroupChat() }) {
                    Text("Clear chat", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
                }
            },
            dismissButton = { TextButton({ confirmClear = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
        )
        if (confirmLeave) AlertDialog(
            onDismissRequest = { confirmLeave = false },
            containerColor = YapSheetPalette.SheetWhite,
            titleContentColor = YapSheetPalette.SheetInk,
            textContentColor = YapSheetPalette.SheetMuted,
            title = { Text("Leave this group?") },
            text = { Text("You will stop receiving its messages. The others drop you without a vote and change the group keys, so you cannot read what is sent after.") },
            confirmButton = {
                TextButton({ confirmLeave = false; onLeaveGroup() }) {
                    Text("Leave", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
                }
            },
            dismissButton = { TextButton({ confirmLeave = false }) { Text("Stay", color = YapSheetPalette.SheetMuted) } }
        )
    }
}

/**
 * The group's settings on a page of their own, reached from the Group settings row on the details page. What each person
 * may change is decided by [GroupSettingsSection] and the group's engine, as before.
 */
@Composable
internal fun GroupSettingsScreenContent(
    group: SecureGroup?,
    back: () -> Unit,
    onChangeSettings: (org.json.JSONObject) -> Unit = {},
    onProposeSettings: (org.json.JSONObject) -> Unit = {},
    onVoteSettings: (String) -> Unit = {}
) {
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Group settings", back)
        Spacer(Modifier.height(10.dp))
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                if (group == null || !group.member) YapSheetInfoBanner("These settings are not available on this phone.")
                else GroupSettingsSection(group, change = onChangeSettings, propose = onProposeSettings, vote = onVoteSettings)
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** Editing the name, description and picture. Only shown to those who may (the engine checks too). */
@Composable
internal fun EditGroupScreen(group: SecureGroup?, model: SecureModel, back: () -> Unit) {
    EditGroupContent(
        group = group,
        groupPhoto = group?.info?.photoHash?.let { model.groupImages[it] },
        locked = model.locked,
        onSave = { name, description, newPhoto, removed ->
            if (group != null) model.setGroupInfo(group.id, name, description, newPhoto, removed)
        },
        back = back
    )
}

@Composable
internal fun EditGroupContent(
    group: SecureGroup?,
    groupPhoto: ImageBitmap?,
    locked: Boolean,
    onSave: (name: String, description: String, newPhoto: ByteArray?, removed: Boolean) -> Unit,
    back: () -> Unit
) {
    var name by rememberSaveable(group?.id) { mutableStateOf(group?.info?.name.orEmpty()) }
    var description by rememberSaveable(group?.id) { mutableStateOf(group?.info?.description.orEmpty()) }
    var newPhoto by remember { mutableStateOf<ByteArray?>(null) }
    var removed by remember { mutableStateOf(false) }
    val pick = rememberGroupPhotoPicker { newPhoto = it; removed = false }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Edit group", back)
        YapSheetSurface {
            if (group == null || !group.canEditInfo) {
                Box(Modifier.padding(22.dp)) {
                    YapSheetInfoBanner("You cannot edit this group.")
                }
                return@YapSheetSurface
            }
            val shown = previewOf(newPhoto) ?: if (removed) null else groupPhoto
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                InfoFields(name, { name = it }, description, { description = it }, shown, pick, { newPhoto = null; removed = true })
                if (group.info.photoHash != null && !group.info.photoHave && newPhoto == null && !removed) {
                    YapSheetInfoBanner("This group's picture has not reached this phone yet.")
                }
                YapSheetInfoBanner(if (group.collective) "Everyone in a collective can edit this. Members see the change in the chat." else "Admins can edit this. Members see the change in the chat.")
                YapSheetPrimaryButton(
                    label = "Save",
                    onClick = {
                        onSave(name.trim(), description.trim(), newPhoto, removed)
                        back()
                    },
                    enabled = !locked && name.isNotBlank()
                )
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** This person's own name in the group, as the group shows it, with a way to change it. */
@Composable
private fun YourNameInGroup(group: SecureGroup, hideNames: Boolean, onSetGroupName: (String) -> Unit) {
    var editing by remember { mutableStateOf(false) }
    var draft by remember(group.myName) { mutableStateOf(group.myName.orEmpty()) }
    val shown = group.people.firstOrNull { it.me }
    FormCard("Your name in this group") {
        if (!editing) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    group.myName ?: if (hideNames) "No name chosen yet" else "Your screen name",
                    color = YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f)
                )
                TextButton({ draft = group.myName ?: ""; editing = true }, Modifier.heightIn(min = 48.dp)) {
                    Text("Edit", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                }
            }
            if (shown != null && group.myName == null && !hideNames) {
                Text("Members who are not your friends see your screen name.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
            }
        } else {
            InfoField("Your name in this group", draft, { draft = it }, NameMax, singleLine = true)
            Row {
                TextButton({ editing = false }, Modifier.heightIn(min = 48.dp)) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
                TextButton({ onSetGroupName(draft.trim()); editing = false }, Modifier.heightIn(min = 48.dp), enabled = draft.isNotBlank()) {
                    Text("Save", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

private fun sampleSecureGroup() = SecureGroup(
    id = "anfield",
    members = 5,
    member = true,
    me = "k1",
    info = GroupInfoView(
        name = "Anfield Crew",
        description = "Match day plans and lift shares."
    ),
    canEditInfo = true,
    people = listOf(
        GroupPerson("k1", "You", "superadmin", me = true),
        GroupPerson("k2", "Priya", "admin", me = false, canRemoveAdmin = true),
        GroupPerson("k3", "Ravi", "member", me = false, canMakeAdmin = true),
        GroupPerson("k4", "Maya", "member", me = false, canMakeAdmin = true),
        GroupPerson("k5", "Sam", "member", me = false, canMakeAdmin = true)
    ),
    settings = GroupSettings(independentApproval = false, groupRevoking = true, minutes = 15),
    myRole = "superadmin",
    canChangeSettings = true,
    canTurnOnCollective = true,
    requests = listOf(
        GroupRequest(proposal = "p1", candidate = "c1", sponsor = "k2", approvals = 1, approvedByMe = false, mine = false)
    )
)

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun GroupCreateScreenPreview() {
    YapTheme(darkTheme = false) {
        GroupCreateContent(
            hideNames = false,
            locked = false,
            createdGroup = null,
            onClearCreatedGroup = {},
            onCreateGroup = { _, _, _, _ -> },
            back = {},
            invite = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun GroupInviteScreenPreview() {
    YapTheme(darkTheme = false) {
        GroupInviteContent(
            group = sampleSecureGroup(),
            groupPhoto = null,
            code = PairingCode(PairOffer("yap://pair/group-invite-preview", 60_000L, false), 42_000L, emptyList()),
            locked = false,
            status = "Identity ready",
            scan = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun GroupJoinScreenPreview() {
    YapTheme(darkTheme = false) {
        GroupJoinContent(
            code = PairingCode(PairOffer("yap://pair/group-join-preview", 60_000L, false), 42_000L, emptyList()),
            locked = false,
            hideNames = false,
            joinGroupName = "",
            onJoinGroupName = {},
            join = null,
            status = "Identity ready",
            scan = {},
            onSendJoinRequest = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun GroupJoinInvitedScreenPreview() {
    YapTheme(darkTheme = false) {
        GroupJoinContent(
            code = PairingCode(PairOffer("yap://pair/group-join-preview", 60_000L, false), 42_000L, emptyList()),
            locked = false,
            hideNames = false,
            joinGroupName = "",
            onJoinGroupName = {},
            join = GroupJoinView(attempt = "a1", inviter = false, state = "invitation_received", group = "anfield"),
            status = "Identity ready",
            scan = {},
            onSendJoinRequest = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun GroupJoinSentScreenPreview() {
    YapTheme(darkTheme = false) {
        GroupJoinContent(
            code = PairingCode(PairOffer("yap://pair/group-join-preview", 60_000L, false), 42_000L, emptyList()),
            locked = false,
            hideNames = false,
            joinGroupName = "",
            onJoinGroupName = {},
            join = GroupJoinView(attempt = "a1", inviter = false, state = "request_sent", group = "anfield"),
            status = "Identity ready",
            scan = {},
            onSendJoinRequest = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun RealGroupDetailsScreenPreview() {
    YapTheme {
        RealGroupDetailsContent(
            group = sampleSecureGroup(),
            groupPhoto = null,
            hideNames = false,
            messages = emptyList(),
            images = emptyMap(),
            back = {},
            message = {},
            invite = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun GroupSettingsScreenPreview() {
    YapTheme {
        GroupSettingsScreenContent(group = sampleSecureGroup(), back = {})
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun EditGroupScreenPreview() {
    YapTheme(darkTheme = false) {
        EditGroupContent(
            group = sampleSecureGroup(),
            groupPhoto = null,
            locked = false,
            onSave = { _, _, _, _ -> },
            back = {}
        )
    }
}

/** Where this phone stands with a member: a friend, a request either way, or the button to ask. */
@Composable
private fun FriendLine(person: GroupPerson, requests: List<FriendRequestView>, onAdd: () -> Unit, onAccept: (String) -> Unit) {
    val r = requests.lastOrNull { it.peer == person.key && it.state in setOf("requested", "waiting", "accepted", "failed") }
    when {
        person.friend -> Text("Friend", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        r?.state == "waiting" -> TextButton({ onAccept(r.id) }, Modifier.heightIn(min = 48.dp)) {
            Text("Accept friend request", color = YapSheetPalette.PillActiveText)
        }
        r?.state == "requested" -> Text("Friend request sent", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        r?.state == "accepted" -> Text("Becoming friends…", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        else -> {
            if (r?.state == "failed") Text("Friend request didn't finish", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
            TextButton(onAdd, Modifier.heightIn(min = 48.dp)) {
                Text(if (r?.state == "failed") "Try again" else "Add as friend", color = YapSheetPalette.PillActiveText)
            }
        }
    }
}
