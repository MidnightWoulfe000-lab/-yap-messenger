package org.yapmessenger.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

@Composable
internal fun YapApp(
    secure: SecureModel, discoverMesh: () -> Unit, scan: () -> Unit, share: (String) -> Unit, profile: ProfileStore, appLock: AppLock? = null) {
    var screen by rememberSaveable { mutableStateOf("chats") }
    var inviteGroupId by rememberSaveable { mutableStateOf("") }
    var preview by rememberSaveable { mutableStateOf(false) }
    var selectedChat by rememberSaveable { mutableStateOf("ravi") }
    var selectedMessage by rememberSaveable { mutableStateOf(0L) }
    var settingsPage by rememberSaveable { mutableStateOf("") }
    var controlsBack by rememberSaveable { mutableStateOf("network") }
    var pairingBack by rememberSaveable { mutableStateOf("chats") }
    var profileBack by rememberSaveable { mutableStateOf("chats") }
    val reduceMotion = profile.reduceMotion
    val context = androidx.compose.ui.platform.LocalContext.current
    var messageAlerts by remember { mutableStateOf(NotificationSettings.messages(context)) }
    var joinAlerts by remember { mutableStateOf(NotificationSettings.joinRequests(context)) }
    var showText by remember { mutableStateOf(NotificationSettings.showText(context)) }
    var previewDraft by rememberSaveable { mutableStateOf("") }
    val livePrefs = remember { ChatPrefs.on(context) }
    val previewPrefs = remember { ChatPrefs() }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val secureId = selectedChat.removePrefix("secure:").takeIf { selectedChat.startsWith("secure:") && !preview }
    val secureContact = secure.snapshot.contacts.firstOrNull { it.id == secureId }
    val groupId = selectedChat.removePrefix("group:").takeIf { selectedChat.startsWith("group:") && !preview }
    val inGroup = groupId != null
    val messages = if (preview) previewConversation(selectedChat) else if (secureId != null) secure.snapshot.history.filter { it.contact == secureId }.map { it.message } else if (groupId != null) groupLines(secure.snapshot.groups.firstOrNull { it.id == groupId }, secure.snapshot.groupChats[groupId].orEmpty()) else emptyList()
    fun avatarOf(contact: String) = secure.snapshot.avatars[contact]?.let { secure.images[it] }
    val chat = if (preview) previewChats.firstOrNull { it.id == selectedChat } ?: previewChats.first()
        else if (secureId != null) ChatSummary(selectedChat, secureContact?.name ?: "Retired contact", secureContact?.phase ?: "Session retired", photo = avatarOf(secureId)) else if (groupId != null) ChatSummary(selectedChat, secure.snapshot.groups.firstOrNull { it.id == groupId }?.let(::groupName) ?: "Group", "", group = true,
            photo = secure.snapshot.groups.firstOrNull { it.id == groupId }?.info?.photoHash?.let { secure.groupImages[it] }) else ChatSummary("", "No conversation", "")
    val realChats = secure.snapshot.contacts.map { contact ->
        val latest = secure.snapshot.history.lastOrNull { it.contact == contact.id }?.message
        ChatSummary("secure:${contact.id}", contact.name, latest?.body ?: contact.phase, latest?.let { chatListTime(it.createdAt) }.orEmpty(), contact.unread, photo = avatarOf(contact.id))
    } + secure.snapshot.groups.map { g ->
        val last = secure.snapshot.groupChats[g.id]?.lastOrNull()
        ChatSummary("group:${g.id}", groupName(g),
            if (g.member) last?.body ?: "No messages yet" else "You were removed from this group. Open it to remove it from this phone.",
            last?.let { chatListTime(it.createdAt) }.orEmpty(), secure.snapshot.groupUnread[g.id] ?: 0, group = true,
            photo = g.info.photoHash?.let { secure.groupImages[it] }, removed = !g.member)
    } + secure.snapshot.waiting.map { w ->
        ChatSummary("waiting:${w.group}", "Waiting to be let in", "Your request was sent. The group appears here when you are let in.", chatListTime(w.since), group = true, waiting = true)
    }
    fun back() {
        // Leaving a chat for the list: its draft is already kept per chat (see the effect below), so the shared box is emptied.
        if (screen == "conversation") secure.draft = ""
        screen = when (screen) {
            "details", "group", "contact_identity" -> "conversation"
            "pairing", "group_invite", "group_join" -> { secure.endGroupInvite(); secure.joinGroupScan = false; pairingBack }
            "group_create" -> "chats"
            "group_edit" -> "group"
            "network" -> "chats"
            "profile" -> profileBack
            "licences" -> "preference"
            "connections" -> controlsBack
            "preference" -> "settings"
            "settings" -> "profile"
            else -> "chats"
        }
    }
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    val pickPhoto = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.GetContent()) { uri ->
        if (uri != null && (secureId != null || groupId != null)) scope.launch {
            val jpeg = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { preparePhoto(context, uri) }
            if (jpeg != null) secure.sendPhoto(secureId ?: groupId!!, jpeg, group = secureId == null)
        }
    }
    val attachmentActions = rememberAttachmentActions(secure, secureId ?: groupId, inGroup = secureId == null && groupId != null)
    fun connections(parent: String) { controlsBack = parent; screen = "connections" }
    fun pair() { secure.scannedQr = ""; secure.endGroupInvite(); secure.joinGroupScan = false; pairingBack = screen; screen = "pairing" }
    fun inviteTo(group: String) { secure.scannedQr = ""; secure.joinGroupScan = false; secure.inviteGroup = group; inviteGroupId = group; pairingBack = "chats"; screen = "group_invite" }
    fun joinGroupFlow() { secure.scannedQr = ""; secure.inviteGroup = null; secure.joinGroupScan = true; pairingBack = "chats"; screen = "group_join" }
    fun profileScreen() { profileBack = screen; screen = "profile" }
    LaunchedEffect(screen, preview) {
        focus.clearFocus()
        if (screen != "conversation") keyboard?.hide()
    }
    // Each chat keeps its own unsent text on this phone; the shared draft box holds only the open chat's.
    LaunchedEffect(screen, selectedChat, secure.draft, preview) {
        if (!preview && screen == "conversation" && (secureId != null || groupId != null)) livePrefs.setDraft(selectedChat, secure.draft)
    }
    LaunchedEffect(screen, messages.size, preview, secureId, groupId) {
        if (!preview && screen == "conversation") { if (secureId != null) secure.markRead(secureId) else if (groupId != null) secure.markGroupRead(groupId) }
        if (!preview && screen == "conversation") ChatAlerts.clear(context, selectedChat)
    }
    // A tapped notification opens its chat, once that chat is known on this phone.
    ChatOpenRequest.chat?.let { requested ->
        val known = if (requested.startsWith("secure:")) secure.snapshot.contacts.any { it.id == requested.removePrefix("secure:") }
            else secure.snapshot.groups.any { it.id == requested.removePrefix("group:") }
        LaunchedEffect(requested, known) { if (known) { preview = false; selectedChat = requested; screen = "conversation"; ChatOpenRequest.chat = null } }
    }
    BackHandler(enabled = screen != "chats" || preview) {
        if (screen == "chats" && preview) preview = false else back()
    }
    if (!profile.onboarded) {
        Column(Modifier.fillMaxSize().background(Ink).safeDrawingPadding().imePadding()) { OnboardingScreen(profile, discoverMesh) }
        return
    }
    val meshLine = if (secure.internetConnected) "Internet relay connected" else if (secure.meshEnabled) (when (secure.localPeers) { 0 -> "Looking for mesh peers"; 1 -> "1 phone on mesh"; else -> "${secure.localPeers} phones on mesh" }) else "Mesh is off"
    Column(Modifier.fillMaxSize().background(Ink).safeDrawingPadding().imePadding()) {
        if (preview) {
            Row(Modifier.fillMaxWidth().background(Blue.copy(alpha = .15f)).padding(start = 16.dp)) {
                Text("Design preview · Sample data", style = MaterialTheme.typography.labelMedium,
                    color = White, modifier = Modifier.weight(1f).padding(vertical = 16.dp))
                TextButton(onClick = { preview = false; screen = "chats" }) { Text("Exit preview") }
            }
        }
        Box(Modifier.weight(1f)) {
            when (screen) {
                "chats" -> ChatsScreen(
                    chats = if (preview) previewChats else realChats,
                    preview = preview,
                    open = { if (!it.startsWith("waiting:")) { if (!preview) secure.draft = livePrefs.draft(it); selectedChat = it; screen = "conversation" } },
                    prefs = if (preview) previewPrefs else livePrefs,
                    clearHistory = if (preview) null else ({ ids -> ids.forEach { id -> if (id.startsWith("secure:")) secure.clearChat(id.removePrefix("secure:")) else if (id.startsWith("group:")) secure.clearGroupChat(id.removePrefix("group:")) } }),
                    markRead = { id -> if (id.startsWith("secure:")) secure.markRead(id.removePrefix("secure:")) else if (id.startsWith("group:")) secure.markGroupRead(id.removePrefix("group:")) },
                    newChat = { if (preview) { selectedChat = "ravi"; screen = "conversation" } else pair() },
                    pairFirst = !preview && secure.snapshot.contacts.isEmpty(),
                    newGroup = { screen = "group_create" }, joinGroup = { joinGroupFlow() },
                    myName = profile.name, myColour = avatarColour(profile.colour), myPhoto = profile.photo, myAvatarShape = profile.avatarShape, meshLine = meshLine,
                    meshActive = secure.internetConnected || secure.localPeers > 0,
                    openProfile = { profileScreen() }, openNetwork = { screen = "network" },
                    dismissWaiting = { secure.removeWaiting(it) })
                "conversation" -> CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) { ConversationScreen(chat, messages, preview, if (secureId != null || inGroup) secure.draft else previewDraft,
                    { if (secureId != null || inGroup) secure.draft = it else previewDraft = it }, (secureId != null || inGroup) && secure.busy,
                    if (secureId != null) secureContact?.phase ?: secure.status.takeUnless { it.startsWith("Identity ready") }.orEmpty() else "",
                    // The sample conversations in the design preview never send anything.
                    if (secureId != null) ({ secure.send(secureId) }) else if (groupId != null) ({ secure.sendGroup(groupId) }) else ({}),
                    back = { back() }, controls = { if (secureId != null) screen = "contact_identity" else if (inGroup) screen = "group" else connections("conversation") },
                    group = { screen = "group" }, details = { selectedMessage = it; screen = "details" },
                    maxBytes = if (secureId != null || inGroup) 4096 else 20,
                    sendEnabled = if (inGroup) !secure.locked else secureId == null || secureContact?.ready == true && !secure.locked,
                    secure = secureId != null || inGroup, images = secure.images,
                    groupMembers = if (inGroup) secure.snapshot.groups.firstOrNull { it.id == groupId }?.members else null,
                    onPhoto = if (secureId != null || inGroup) ({ pickPhoto.launch("image/*") }) else null,
                    onDelete = if (secureId != null) ({ m -> secure.deleteMessage(secureId, m.id) }) else if (groupId != null) ({ m -> m.gid?.let { secure.deleteGroupMessage(groupId, it) } }) else null) }
                "network" -> NetworkScreen(
                    preview, reduceMotion, manage = { connections("network") }, back = { back() },
                    meshPeers = secure.localPeers, internet = secure.internetConnected, meshVisible = secure.meshDiscoverable,
                    meshLinks = secure.localLinks, myName = profile.name, myColour = avatarColour(profile.colour),
                    myPhoto = profile.photo, myAvatarShape = profile.avatarShape
                )
                "settings" -> SettingsScreen(open = { settingsPage = it; screen = "preference" }, back = { back() },
                    preview = if (BuildConfig.DEBUG) ({ preview = true; selectedChat = "ravi"; screen = "chats" }) else null)
                "preference" -> when {
                    !preview && settingsPage == "Privacy & identity" -> SecureIdentityScreen(secure, back = { back() })
                    !preview && settingsPage == "Data & storage" -> SecureStorageScreen(secure, back = { back() })
                    !preview && settingsPage == "Network & connections" -> SecureConnectionsScreen(secure, discoverMesh, back = { back() })
                    !preview && settingsPage == "About Yap" -> AboutMessagingScreen(licences = { screen = "licences" }, back = { back() })
                    else -> PreferenceScreen(settingsPage, preview, reduceMotion,
                        { profile.updateReduceMotion(it) }, back = { back() }, network = { connections("settings") },
                        appLockEnabled = appLock?.enabled == true, appLockUnavailable = appLock?.unavailableReason() ?: if (appLock == null) "Not available in this preview." else null,
                        onAppLock = { appLock?.turn(it) },
                        hideNames = secure.snapshot.hideNames, onHideNames = { secure.setHideNames(it) },
                        messageAlerts = messageAlerts, onMessageAlerts = { messageAlerts = it; NotificationSettings.setMessages(context, it) },
                        joinAlerts = joinAlerts, onJoinAlerts = { joinAlerts = it; NotificationSettings.setJoinRequests(context, it) },
                        showText = showText, onShowText = { showText = it; NotificationSettings.setShowText(context, it) })
                }
                "connections" -> SecureConnectionsScreen(secure, discoverMesh, back = { back() })
                "group_invite" -> GroupInviteScreen(secure, scan, discoverMesh, back = { back() }, groupId = inviteGroupId.ifEmpty { null })
                "group_join" -> GroupJoinScreen(secure, scan, discoverMesh, back = { back() })
                "pairing" -> PairingScreen(secure, scan, share, discoverMesh, profile.name, back = { back() })
                "profile" -> ProfileScreen(profile, secure.snapshot.identity, addFriend = { pair() }, openSettings = { screen = "settings" }, back = { back() })
                "contact_identity" -> CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) { SecureContactScreen(secureContact, secure, share, back = { back() }) }
                "licences" -> MessagingLicencesScreen(back = { back() })
                "details" -> messages.firstOrNull { it.id == selectedMessage }?.let { MessageDetailsScreen(it, preview) { back() } }
                    ?: MissingMessageScreen { back() }
                "group_edit" -> EditGroupScreen(secure.snapshot.groups.firstOrNull { it.id == groupId }, secure, back = { back() })
                "group_create" -> GroupCreateScreen(secure, back = { back() }, invite = { inviteTo(it) })
                "group" -> if (inGroup) CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) { RealGroupDetailsScreen(secure.snapshot.groups.firstOrNull { it.id == groupId }, secure, back = { back() }, message = { screen = "conversation" }, invite = { inviteTo(it) }, edit = { screen = "group_edit" }) }
                    else GroupDetailsScreen(chat, back = { back() }, message = { screen = "conversation" })
            }
        }
    }
}

/**
 * The messages of a group with a line wherever its name, description or picture was changed
 * ("Sam changed the group name to ..."), placed by when this phone first saw the change. The
 * first info of a group makes no line. Members are named as the group's records allow: "You"
 * or a short form of the key.
 */
internal fun groupLines(group: SecureGroup?, messages: List<ChatMessage>): List<ChatMessage> {
    if (group == null || group.info.changes.isEmpty()) return messages
    val lines = group.info.changes.flatMap { c ->
        val who = c.authorName
        val texts = buildList {
            c.name?.let { add("$who changed the group name to \u201C$it\u201D") }
            if (c.description != null) add(if (c.description.isBlank()) "$who removed the group description" else "$who changed the group description")
            if (c.photoChanged) add("$who changed the group picture")
        }
        texts.mapIndexed { i, text -> ChatMessage(false, text, id = -(1L + (c.event.hashCode().toLong() and 0x7fffffffL) * 4 + i), createdAt = c.at, notice = true, group = true) }
    }
    return (messages + lines).sortedBy { it.createdAt }
}
