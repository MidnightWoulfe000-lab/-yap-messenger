package org.yapmessenger.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.animation.*
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.updateTransition
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.runtime.saveable.rememberSaveable
import java.io.File
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import org.json.JSONObject

internal interface YapAppHost {
    val onboarded: Boolean
    val myName: String
    val myColour: Int
    val myAvatar: AvatarSpec?
    val myPhoto: ImageBitmap?
    val myPhotoSaving: Boolean
    val myPhotoError: String
    val reduceMotion: Boolean
    fun updateReduceMotion(enabled: Boolean)
    val darkModeOverride: Boolean?
    fun updateDarkMode(enabled: Boolean)
    fun saveProfile(name: String, colour: Int, avatar: AvatarSpec?)
    fun finishOnboarding(name: String, colour: Int, avatar: AvatarSpec?)
    fun removeProfilePhoto()

    val snapshot: SecureSnapshot
    val images: Map<String, ImageBitmap>
    val groupImages: Map<String, ImageBitmap>
    var draft: String
    /** The message the next text answers (a reply), or null. */
    var replyTo: ReplyTarget?
    fun react(chat: String, msgId: String, emoji: String)
    fun forward(items: List<ChatMessage>, targets: List<String>)
    val busy: Boolean
    val locked: Boolean
    val searching: Boolean
    val status: String
    val meshEnabled: Boolean
    /**
     * Sends a flare to friends over the internet route: [to] holds the ids of the chosen friends, and null means all friends.
     * [done] gets null when it was queued, or the reason.
     */
    fun postFriendsFlare(kind: FlareKind, data: ByteArray, to: List<String>?, done: (String?) -> Unit) = done("Flares to friends are not available here.")
    /** Sends a flare to the phones linked now over the mesh. */
    fun postNearbyFlare(kind: FlareKind, data: ByteArray, capturedAtElapsed: Long, done: (String?) -> Unit) = done(FlareHost.NOT_AVAILABLE)
    /** Nearby messaging is running only for a pairing in progress. */
    val pairingOnly: Boolean get() = false
    val localPeers: Int
    val localLinks: List<MeshLink>
    val meshDiscoverable: Boolean
    /** Whether messages also travel over the internet (public relays through Tor). */
    val internetMessages: Boolean
    fun switchInternetMessages(on: Boolean)
    /** Wake-ups and Direct, shown under Messages over the internet. */
    val internetOptions: InternetOptions
    val directReach: List<DirectReach>
    val directStatus: DirectStatus
    val relayQueued: Int
    val createdGroup: String?
    fun clearCreatedGroup()
    var joinGroupName: String

    val appLockEnabled: Boolean
    val appLockUnavailable: String?
    fun setAppLock(enabled: Boolean)

    var messageAlerts: Boolean
    var joinAlerts: Boolean
    var showText: Boolean
    val livePrefs: ChatPrefs
    val offerDesignPreview: Boolean
    /** Profile backup: the Backup page's controls, and what the engine says about restored friends and groups being rejoined. */
    val backup: BackupControls get() = NoBackupControls
    val backupView: BackupView get() = BackupView()

    @Composable fun rememberPairingCodeState(joinGroup: Boolean, inviteGroup: String?): PairingCode
    @Composable fun rememberAttachments(target: String?, inGroup: Boolean): AttachmentActions?

    fun discoverMesh()
    fun scan()
    /** A code read by tapping phones: handled exactly like a scanned QR code. */
    fun tapRead(text: String)
    fun share(text: String)
    fun beginPairing()
    fun beginGroupInvite(group: String)
    fun beginGroupJoin()
    fun endPairingFlows()
    fun send(contactId: String)
    fun sendGroup(groupId: String)
    fun sendPhoto(targetId: String, jpeg: ByteArray, group: Boolean)
    fun deleteMessage(contactId: String, messageId: Long)
    fun deleteGroupMessage(groupId: String, msgId: String)
    fun markRead(contactId: String)
    fun markGroupRead(groupId: String)
    fun clearChat(contactId: String)
    fun clearGroupChat(groupId: String)
    fun removeWaiting(groupId: String)
    fun setHideNames(hide: Boolean)
    fun reopen()
    fun disableMesh()
    fun retry()
    fun clearHistory()
    fun setAttachmentLimit(limit: Long)
    fun retire(contactId: String)
    fun importPairing(qr: String, name: String)
    fun createGroup(collective: Boolean, name: String, description: String, photo: ByteArray?, myName: String)
    fun sendJoinRequest(attempt: String)
    fun approveJoin(groupId: String, proposal: String)
    fun admitJoin(groupId: String, proposal: String)
    fun voteRemoval(groupId: String, proposal: String)
    fun proposeRemoval(groupId: String, key: String)
    fun setAdmin(groupId: String, key: String, admin: Boolean)
    fun requestFriend(groupId: String, key: String)
    fun acceptFriend(request: String)
    fun ignoreFriend(request: String)
    fun changeSettings(groupId: String, obj: JSONObject)
    fun proposeSettings(groupId: String, obj: JSONObject)
    fun voteSettings(groupId: String, proposal: String)
    fun setGroupName(groupId: String, name: String)
    fun leaveGroup(groupId: String)
    fun leaveGroupHere(groupId: String)
    fun setGroupInfo(groupId: String, name: String, description: String, newPhoto: ByteArray?, removed: Boolean)
}

@Composable
private fun rememberSecureAppHost(
    secure: SecureModel,
    discoverMesh: () -> Unit,
    scan: () -> Unit,
    share: (String) -> Unit,
    profile: ProfileStore,
    appLock: AppLock?
): YapAppHost {
    val context = LocalContext.current
    val livePrefs = remember { ChatPrefs.on(context) }
    var msgAlerts by remember { mutableStateOf(NotificationSettings.messages(context)) }
    var joinReqAlerts by remember { mutableStateOf(NotificationSettings.joinRequests(context)) }
    var showMsgText by remember { mutableStateOf(NotificationSettings.showText(context)) }
    StylePictureSync(profile, secure)
    // A restore just finished: the name and chat settings it brought back are taken once, by the screens that own them.
    val restored = secure.restoredProfile
    LaunchedEffect(restored) {
        if (restored != null) {
            profile.finishOnboarding(restored.name, profile.colour, profile.avatar)
            BackupSettingsCodec.apply(restored.settings, livePrefs)
            secure.restoredProfile = null
        }
    }
    return remember(secure, profile, appLock, discoverMesh, scan, share) {
        object : YapAppHost {
            override val onboarded get() = profile.onboarded
            override val myName get() = profile.name
            override val myColour get() = profile.colour
            override val myAvatar get() = profile.avatar
            override val myPhoto get() = profile.photo
            override val myPhotoSaving get() = profile.photoSaving
            override val myPhotoError get() = profile.photoError
            override val reduceMotion get() = profile.reduceMotion
            override fun updateReduceMotion(enabled: Boolean) = profile.updateReduceMotion(enabled)
            override val darkModeOverride get() = profile.darkModeOverride
            override fun updateDarkMode(enabled: Boolean) = profile.updateDarkMode(enabled)
            override fun saveProfile(name: String, colour: Int, avatar: AvatarSpec?) = profile.save(name, colour, avatar)
            override fun finishOnboarding(name: String, colour: Int, avatar: AvatarSpec?) = profile.finishOnboarding(name, colour, avatar)
            override fun removeProfilePhoto() = profile.removePhoto()

            override val snapshot get() = secure.snapshot
            override val images get() = secure.images
            override val groupImages get() = secure.groupImages
            override var draft: String
                get() = secure.draft
                set(value) { secure.draft = value }
            override var replyTo: ReplyTarget?
                get() = secure.replyTo
                set(value) { secure.replyTo = value }
            override fun react(chat: String, msgId: String, emoji: String) = secure.react(chat, msgId, emoji)
            override fun forward(items: List<ChatMessage>, targets: List<String>) = secure.forward(items, targets)
            override val busy get() = secure.busy
            override val locked get() = secure.locked
            override val searching get() = secure.searching
            override val status get() = secure.status
            override val meshEnabled get() = secure.meshEnabled
            override fun postFriendsFlare(kind: FlareKind, data: ByteArray, to: List<String>?, done: (String?) -> Unit) = secure.postFriendsFlare(kind, data, to, done)
            override fun postNearbyFlare(kind: FlareKind, data: ByteArray, capturedAtElapsed: Long, done: (String?) -> Unit) = secure.postNearbyFlare(kind, data, capturedAtElapsed, done)
            override val pairingOnly get() = secure.pairingOnly
            override val localPeers get() = secure.localPeers
            override val localLinks get() = secure.localLinks
            override val meshDiscoverable get() = secure.meshDiscoverable
            override val internetMessages get() = secure.internetMessages
            override fun switchInternetMessages(on: Boolean) = secure.switchInternetMessages(on)
            override val internetOptions get() = secure.internetOptions
            override val directReach get() = secure.directReach
            override val directStatus get() = secure.directStatus
            override val relayQueued get() = secure.relayQueued
            override val createdGroup get() = secure.createdGroup
            override fun clearCreatedGroup() { secure.createdGroup = null }
            override var joinGroupName: String
                get() = secure.joinGroupName
                set(value) { secure.joinGroupName = value }

            override val appLockEnabled get() = appLock?.enabled == true
            override val appLockUnavailable get() = appLock?.unavailableReason() ?: if (appLock == null) "Not available in this preview." else null
            override fun setAppLock(enabled: Boolean) { appLock?.turn(enabled) }

            override var messageAlerts: Boolean
                get() = msgAlerts
                set(value) { msgAlerts = value; NotificationSettings.setMessages(context, value) }
            override var joinAlerts: Boolean
                get() = joinReqAlerts
                set(value) { joinReqAlerts = value; NotificationSettings.setJoinRequests(context, value) }
            override var showText: Boolean
                get() = showMsgText
                set(value) { showMsgText = value; NotificationSettings.setShowText(context, value) }
            override val livePrefs get() = livePrefs
            override val offerDesignPreview get() = BuildConfig.DEBUG
            override val backup = SecureBackupControls(context, secure, appLock)
            override val backupView get() = secure.backupView

            @Composable
            override fun rememberPairingCodeState(joinGroup: Boolean, inviteGroup: String?) =
                rememberPairingCode(secure, discoverMesh, joinGroup = joinGroup, inviteGroup = inviteGroup)

            @Composable
            override fun rememberAttachments(target: String?, inGroup: Boolean) =
                rememberAttachmentActions(secure, target, inGroup)

            override fun discoverMesh() = discoverMesh.invoke()
            override fun scan() = scan.invoke()
            override fun tapRead(text: String) { secure.scannedQr = text }
            override fun share(text: String) = share.invoke(text)
            override fun beginPairing() { secure.scannedQr = ""; secure.endGroupInvite(); secure.joinGroupScan = false }
            override fun beginGroupInvite(group: String) { secure.scannedQr = ""; secure.joinGroupScan = false; secure.inviteGroup = group }
            override fun beginGroupJoin() { secure.scannedQr = ""; secure.inviteGroup = null; secure.joinGroupScan = true }
            override fun endPairingFlows() { secure.endGroupInvite(); secure.joinGroupScan = false }
            override fun send(contactId: String) = secure.send(contactId)
            override fun sendGroup(groupId: String) = secure.sendGroup(groupId)
            override fun sendPhoto(targetId: String, jpeg: ByteArray, group: Boolean) = secure.sendPhoto(targetId, jpeg, group)
            override fun deleteMessage(contactId: String, messageId: Long) = secure.deleteMessage(contactId, messageId)
            override fun deleteGroupMessage(groupId: String, msgId: String) = secure.deleteGroupMessage(groupId, msgId)
            override fun markRead(contactId: String) = secure.markRead(contactId)
            override fun markGroupRead(groupId: String) = secure.markGroupRead(groupId)
            override fun clearChat(contactId: String) = secure.clearChat(contactId)
            override fun clearGroupChat(groupId: String) = secure.clearGroupChat(groupId)
            override fun removeWaiting(groupId: String) = secure.removeWaiting(groupId)
            override fun setHideNames(hide: Boolean) = secure.setHideNames(hide)
            override fun reopen() = secure.reopen()
            override fun disableMesh() = secure.disableMesh()
            override fun retry() = secure.retry()
            override fun clearHistory() = secure.clearHistory()
            override fun setAttachmentLimit(limit: Long) = secure.setAttachmentLimit(limit)
            override fun retire(contactId: String) = secure.retire(contactId)
            override fun importPairing(qr: String, name: String) = secure.importPairing(qr, name)
            override fun createGroup(collective: Boolean, name: String, description: String, photo: ByteArray?, myName: String) =
                secure.createGroup(collective, name, description, photo, myName)
            override fun sendJoinRequest(attempt: String) = secure.sendJoinRequest(attempt)
            override fun approveJoin(groupId: String, proposal: String) = secure.approveJoin(groupId, proposal)
            override fun admitJoin(groupId: String, proposal: String) = secure.admitJoin(groupId, proposal)
            override fun voteRemoval(groupId: String, proposal: String) = secure.voteRemoval(groupId, proposal)
            override fun proposeRemoval(groupId: String, key: String) = secure.proposeRemoval(groupId, key)
            override fun setAdmin(groupId: String, key: String, admin: Boolean) = secure.setAdmin(groupId, key, admin)
            override fun requestFriend(groupId: String, key: String) = secure.requestFriend(groupId, key)
            override fun acceptFriend(request: String) = secure.acceptFriend(request)
            override fun ignoreFriend(request: String) = secure.ignoreFriend(request)
            override fun changeSettings(groupId: String, obj: JSONObject) = secure.changeSettings(groupId, obj)
            override fun proposeSettings(groupId: String, obj: JSONObject) = secure.proposeSettings(groupId, obj)
            override fun voteSettings(groupId: String, proposal: String) = secure.voteSettings(groupId, proposal)
            override fun setGroupName(groupId: String, name: String) = secure.setGroupName(groupId, name)
            override fun leaveGroup(groupId: String) = secure.leaveGroup(groupId)
            override fun leaveGroupHere(groupId: String) = secure.leaveGroupHere(groupId)
            override fun setGroupInfo(groupId: String, name: String, description: String, newPhoto: ByteArray?, removed: Boolean) =
                secure.setGroupInfo(groupId, name, description, newPhoto, removed)
        }
    }
}

@Composable
internal fun YapApp(
    secure: SecureModel, discoverMesh: () -> Unit, scan: () -> Unit, share: (String) -> Unit, profile: ProfileStore, appLock: AppLock? = null) {
    val host = rememberSecureAppHost(secure, discoverMesh, scan, share, profile, appLock)
    val offer = secure.restoreOffer
    val dark = host.darkModeOverride ?: isSystemInDarkTheme()
    when {
        // This phone's Yap now lives on another phone (profile backup, spec 11.3): nothing else is shown.
        secure.backupView.moved -> YapTheme(darkTheme = dark) { MovedScreen() }
        // A backup is waiting and nothing has been made on this phone yet: ask first (spec 7).
        offer != null -> YapTheme(darkTheme = dark) {
            RestoreScreen(offer, secure.restoreWorking, secure.restoreError, secure::inspectStrict, secure::backupCheckCode,
                { secure.restoreEasy() }, { code -> secure.restoreStrict(code) }, { secure.declineRestore() })
        }
        else -> YapAppContent(
            host = host,
            profileStoreForLive = profile
        )
    }
}

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun YapAppContent(
    host: YapAppHost,
    initialScreen: String = "chats",
    initialSelectedChat: String = "ravi",
    profileStoreForLive: ProfileStore? = null
) {
    var screen by rememberSaveable { mutableStateOf(initialScreen) }
    var inviteGroupId by rememberSaveable { mutableStateOf("") }
    var preview by rememberSaveable { mutableStateOf(false) }
    var selectedChat by rememberSaveable { mutableStateOf(initialSelectedChat) }
    var selectedMessage by rememberSaveable { mutableStateOf(0L) }
    var settingsPage by rememberSaveable { mutableStateOf("") }
    var controlsBack by rememberSaveable { mutableStateOf("network") }
    // Where Back goes from Wake-ups and Advanced: the Connections screen or the Settings page that shows it.
    var connectionsSubBack by rememberSaveable { mutableStateOf("connections") }
    var identityFromSecurity by rememberSaveable { mutableStateOf(false) }
    var securityFromFlare by rememberSaveable { mutableStateOf(false) }
    // Where Back goes from the Flare page: Chats or Settings, whichever it was opened from.
    var flareBack by rememberSaveable { mutableStateOf("chats") }
    var pairingBack by rememberSaveable { mutableStateOf("chats") }
    var showOnboardingAvatarSheet by rememberSaveable { mutableStateOf(false) }
    var showProfileAvatarSheet by rememberSaveable { mutableStateOf(false) }
    val reduceMotion = host.reduceMotion
    val context = LocalContext.current
    // One flag for every animation: the in-app Reduce motion switch and Android's animator scale (see YapMotion).
    val motion = yapMotionAllowed() && !reduceMotion
    val inspecting = LocalInspectionMode.current
    var previewDraft by rememberSaveable { mutableStateOf("") }
    var forwarding by remember { mutableStateOf<List<ChatMessage>?>(null) }
    val livePrefs = host.livePrefs
    val previewPrefs = remember { ChatPrefs() }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val snapshot = host.snapshot
    val secureId = selectedChat.removePrefix("secure:").takeIf { selectedChat.startsWith("secure:") && !preview }
    val secureContact = snapshot.contacts.firstOrNull { it.id == secureId }
    val groupId = selectedChat.removePrefix("group:").takeIf { selectedChat.startsWith("group:") && !preview }
    val inGroup = groupId != null
    val messages = if (preview) previewConversation(selectedChat)
        else if (secureId != null) snapshot.history.filter { it.contact == secureId }.map { it.message }
        else if (groupId != null) groupLines(snapshot.groups.firstOrNull { it.id == groupId }, snapshot.groupChats[groupId].orEmpty())
        else emptyList()
    fun avatarOf(contact: String) = snapshot.avatars[contact]?.let { host.images[it] }
    val chat = if (preview) previewChats.firstOrNull { it.id == selectedChat } ?: previewChats.first()
        else if (secureId != null) ChatSummary(selectedChat, secureContact?.name ?: "Retired contact", secureContact?.phase ?: "Session retired", photo = avatarOf(secureId))
        else if (groupId != null) ChatSummary(selectedChat, snapshot.groups.firstOrNull { it.id == groupId }?.let(::groupName) ?: "Group", "", group = true,
            photo = snapshot.groups.firstOrNull { it.id == groupId }?.info?.photoHash?.let { host.groupImages[it] })
        else ChatSummary("", "No conversation", "")
    val realChats = snapshot.contacts.map { contact ->
        val latest = snapshot.history.lastOrNull { it.contact == contact.id }?.message
        ChatSummary("secure:${contact.id}", contact.name,
            if (contact.reconnecting || contact.needsScan) BackupWords.friendLine(contact.needsScan) else latest?.let(::previewLine) ?: contact.phase, latest?.let { chatListTime(it.createdAt) }.orEmpty(), contact.unread, photo = avatarOf(contact.id), lastAt = latest?.createdAt ?: 0)
    } + snapshot.groups.map { g ->
        val last = snapshot.groupChats[g.id]?.lastOrNull()
        ChatSummary("group:${g.id}", groupName(g),
            if (g.member) last?.let(::previewLine) ?: "No messages yet" else "You were removed from this group. Open it to remove it from this phone.",
            last?.let { chatListTime(it.createdAt) }.orEmpty(), snapshot.groupUnread[g.id] ?: 0, group = true,
            photo = g.info.photoHash?.let { host.groupImages[it] }, removed = !g.member, lastAt = last?.createdAt ?: 0)
    } + host.backupView.let { backup ->
        // Friends and groups brought back from a backup that have not answered yet. No delivery or route is claimed.
        val known = snapshot.contacts.map { it.id }.toSet()
        backup.restoredFriends.filterKeys { it !in known }.map { (id, f) ->
            ChatSummary("waiting:friend:$id", f.name.ifEmpty { "Friend" }, BackupWords.friendLine(f.needsScan), reconnecting = true)
        } + backup.returning.map { g ->
            ChatSummary("waiting:return:${g.group}", g.name.ifEmpty { "Group" }, BackupWords.groupLine(g.status), group = true, reconnecting = true)
        }
    } + snapshot.waiting.map { w ->
        ChatSummary("waiting:${w.group}", "Waiting to be let in", "Your request was sent. The group appears here when you are let in.", chatListTime(w.since), group = true, waiting = true)
    }
    if (host.backup.freshPrompt && host.onboarded && !preview) {
        FreshBackupPrompt(host.backup.mode, dismiss = host.backup::dismissFreshPrompt, openBackup = { settingsPage = "Data & storage"; screen = "backup" })
    }
    fun back() {
        // Leaving a chat for the list: its draft is already kept per chat (see the effect below), so the shared box is emptied.
        if (screen == "conversation") { host.draft = ""; host.replyTo = null }
        screen = when (screen) {
            "details", "group", "contact_identity" -> "conversation"
            "group_settings" -> "group"
            "pairing", "group_invite", "group_join" -> { host.endPairingFlows(); pairingBack }
            "group_create" -> "chats"
            "group_edit" -> "group"
            "network" -> "chats"
            "profile" -> "settings"
            "flare" -> flareBack
            "licences" -> "preference"
            "backup" -> "preference"
            "connections" -> controlsBack
            "relays" -> "network"
            "wakeups", "advanced_connections" -> connectionsSubBack
            "preference" -> if (identityFromSecurity && settingsPage == "Privacy & identity") { identityFromSecurity = false; settingsPage = "Enhanced security"; "preference" }
                else if (securityFromFlare && settingsPage == "Enhanced security") { securityFromFlare = false; "flare" } else "settings"
            "settings" -> "chats"
            else -> "chats"
        }
    }
    val scope = rememberCoroutineScope()
    val attachmentActions = host.rememberAttachments(secureId ?: groupId, inGroup = secureId == null && groupId != null)
    // A photo, GIF or sticker from the gallery or from the keyboard. A GIF is sent whole so it stays animated; anything else is a photo.
    var preparingNote by remember { mutableStateOf<String?>(null) }
    suspend fun sendPictureNow(picture: PictureToSend?, fromKeyboard: Boolean = false) {
        val target = secureId ?: groupId ?: return
        val sendAs = secureId == null
        deliverPicture(picture, attachmentActions, fromKeyboard, preparing = { preparingNote = if (it) PreparingGifMessage else null }) { jpeg -> host.sendPhoto(target, jpeg, group = sendAs) }
    }
    fun sendPicture(picture: PictureToSend?, fromKeyboard: Boolean = false) { scope.launch { sendPictureNow(picture, fromKeyboard) } }
    // A picture chosen in the gallery or the attach sheet: a photo of any size is scaled and compressed from its address, a GIF is kept whole.
    suspend fun sendChosenNow(uri: android.net.Uri) {
        val target = secureId ?: groupId ?: return
        val sendAs = secureId == null
        deliverChosenPicture(context, uri, attachmentActions, preparing = { preparingNote = if (it) PreparingGifMessage else null }) { jpeg -> host.sendPhoto(target, jpeg, group = sendAs) }
    }
    // A caption goes as an ordinary message after the pictures. [reply] is the reply that was pending when it was written.
    fun sendCaption(text: String, reply: ReplyTarget?) {
        val id = secureId ?: groupId ?: return
        if (text.isNotBlank()) sendWhenFree(host, id, group = secureId == null, text, reply)
    }
    val pickPhoto = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.GetContent()) { uri ->
        if (uri != null && (secureId != null || groupId != null)) scope.launch { sendChosenNow(uri) }
    }
    val pickAudio = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && (secureId != null || groupId != null)) scope.launch {
            val picked = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { readPickedFile(context, uri) }
            when {
                picked == null -> attachmentActions?.setNotice("That file could not be read.")
                picked.tooBig -> attachmentActions?.setNotice(BigFilesMessage)
                else -> attachmentActions?.sendFile(picked.name, picked.mime, picked.bytes)
            }
        }
    }
    // Photos and videos chosen in the attach sheet, then the caption. A video is sent as a file, so a big one is refused in plain words.
    fun sendPicked(uris: List<android.net.Uri>, caption: String) {
        if (secureId == null && groupId == null) return
        val reply = host.replyTo
        scope.launch {
            for (uri in uris) {
                if (context.contentResolver.getType(uri).orEmpty().startsWith("video/")) {
                    val picked = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { readPickedFile(context, uri) }
                    when {
                        picked == null -> attachmentActions?.setNotice("That video could not be read.")
                        picked.tooBig -> attachmentActions?.setNotice(BigFilesMessage)
                        else -> attachmentActions?.sendFile(picked.name, picked.mime, picked.bytes)
                    }
                } else sendChosenNow(uri)
            }
            sendCaption(caption, reply)
        }
    }
    // The camera button: the phone's own camera app writes the photo to a private cache file, and it is shown with a caption field before it is sent.
    var shotPath by rememberSaveable { mutableStateOf<String?>(null) }
    var previewPath by rememberSaveable { mutableStateOf<String?>(null) }
    val takePicture = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.TakePicture()) { done ->
        val file = shotPath?.let(::File)
        if (done && file != null && file.length() > 0) previewPath = file.absolutePath else file?.delete()
        shotPath = null
    }
    fun launchCamera() {
        val (file, uri) = newCaptureFile(context)
        shotPath = file.absolutePath
        takePicture.launch(uri)
    }
    val cameraPermission = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) launchCamera() else attachmentActions?.setNotice("Yap needs the camera permission to take a photo.")
    }
    fun openCamera() {
        if (inspecting) return
        if (context.checkSelfPermission(android.Manifest.permission.CAMERA) == android.content.pm.PackageManager.PERMISSION_GRANTED) launchCamera()
        else cameraPermission.launch(android.Manifest.permission.CAMERA)
    }
    // The photo just taken, shown over the chat with a caption field and send button (see the overlay passed to ConversationScreen).
    // The last photo is kept for the length of the exit fade, so the preview does not vanish at once.
    var lastPreviewPath by remember { mutableStateOf<String?>(null) }
    if (previewPath != null) lastPreviewPath = previewPath
    val cameraPreview: @Composable BoxScope.() -> Unit = {
        AnimatedVisibility(
            previewPath != null,
            enter = YapMotion.enterOr(motion) { YapMotion.scrimIn() },
            exit = YapMotion.exitOr(motion) { YapMotion.scrimOut() }
        ) { (previewPath ?: lastPreviewPath)?.let { path ->
            val file = File(path)
            CapturePreview(
                file,
                onSend = { caption ->
                    previewPath = null
                    val reply = host.replyTo
                    scope.launch {
                        val jpeg = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { preparePhoto(context, android.net.Uri.fromFile(file)) }
                        val target = secureId ?: groupId
                        if (jpeg != null && target != null) { host.sendPhoto(target, jpeg, group = secureId == null); sendCaption(caption, reply) }
                        else attachmentActions?.setNotice(PictureNotReadMessage)
                        file.delete()
                    }
                },
                onRetake = { file.delete(); previewPath = null; openCamera() },
                onCancel = { file.delete(); previewPath = null }
            )
        } }
    }
    val inChatForAttach = secureId != null || groupId != null
    val attach = if (inChatForAttach && !inspecting) AttachChoices(
        gallery = { pickPhoto.launch("image/*") },
        camera = ::openCamera,
        files = { attachmentActions?.pickFile?.invoke() },
        audio = { pickAudio.launch(arrayOf("audio/*")) },
        send = ::sendPicked
    ) else null
    fun connections(parent: String) { controlsBack = parent; screen = "connections" }
    fun connectionsSub(page: String) { connectionsSubBack = screen; screen = page }
    fun pair() { host.beginPairing(); pairingBack = screen; screen = "pairing" }
    fun inviteTo(group: String) { host.beginGroupInvite(group); inviteGroupId = group; pairingBack = "chats"; screen = "group_invite" }
    fun joinGroupFlow() { host.beginGroupJoin(); pairingBack = "chats"; screen = "group_join" }
    fun settingsScreen() { screen = "settings" }
    LaunchedEffect(screen, preview) {
        focus.clearFocus()
        if (screen != "conversation") keyboard?.hide()
    }
    // Each chat keeps its own unsent text on this phone; the shared draft box holds only the open chat's.
    LaunchedEffect(screen, selectedChat, host.draft, preview) {
        if (!preview && screen == "conversation" && (secureId != null || groupId != null)) livePrefs.setDraft(selectedChat, host.draft)
    }
    LaunchedEffect(screen, messages.size, preview, secureId, groupId) {
        if (!preview && screen == "conversation") { if (secureId != null) host.markRead(secureId) else if (groupId != null) host.markGroupRead(groupId) }
        if (!inspecting && !preview && screen == "conversation") ChatAlerts.clear(context, selectedChat)
    }
    if (!inspecting) {
        // A tapped notification opens its chat, once that chat is known on this phone.
        ChatOpenRequest.chat?.let { requested ->
            val known = if (requested.startsWith("secure:")) snapshot.contacts.any { it.id == requested.removePrefix("secure:") }
                else snapshot.groups.any { it.id == requested.removePrefix("group:") }
            LaunchedEffect(requested, known) { if (known) { preview = false; selectedChat = requested; screen = "conversation"; ChatOpenRequest.chat = null } }
        }
    }
    BackHandler(enabled = screen != "chats" || preview) {
        if (screen == "chats" && preview) preview = false else back()
    }
    val darkTheme = host.darkModeOverride ?: isSystemInDarkTheme()
    YapTheme(darkTheme = darkTheme) {
    ProvideYapMotion(reduceMotion) {
    // Onboarding and the app swap with the sibling fade.
    AnimatedContent(host.onboarded, Modifier.fillMaxSize(), transitionSpec = {
        if (motion) YapMotion.siblingIn() togetherWith YapMotion.siblingOut() else EnterTransition.None togetherWith ExitTransition.None
    }, label = "onboarded") { onboarded ->
    if (!onboarded) {
        Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk).statusBarsPadding().displayCutoutPadding().imePadding()) {
            if (profileStoreForLive != null) {
                OnboardingScreen(profileStoreForLive, host::discoverMesh, onRequestBackground = { BatteryPrompt.request(context) })
            } else {
                OnboardingContent(
                    initialName = host.myName,
                    initialColour = host.myColour,
                    initialAvatar = host.myAvatar,
                    reduceMotion = host.reduceMotion,
                    photo = host.myPhoto,
                    photoSaving = host.myPhotoSaving,
                    photoError = host.myPhotoError,
                    onPickPhoto = { showOnboardingAvatarSheet = false },
                    onRemovePhoto = host::removeProfilePhoto,
                    onFinish = host::finishOnboarding,
                    enableNearby = host::discoverMesh,
                    showAvatarSheet = showOnboardingAvatarSheet,
                    onShowAvatarSheet = { showOnboardingAvatarSheet = it },
                    onRequestBackground = { BatteryPrompt.request(context) }
                )
            }
            Spacer(Modifier.fillMaxWidth().background(YapSheetPalette.SheetWhite).windowInsetsBottomHeight(WindowInsets.navigationBars))
        }
    } else {
    // Flare (debug builds only until its cryptography is reviewed): one session for the running app.
    val flareSession = if (!preview && !inspecting && FlareAvailability.tabShown) remember { FlareRuntime.session(context) } else null
    LaunchedEffect(host.meshEnabled) { FlareRuntime.nearbyOn = host.meshEnabled; flareSession?.tick(host.meshEnabled); flareSession?.let { FlareRuntime.sync(context) } }
    // Enhanced security: what its master switch changed, and whether "Turn Flare off" is on.
    val securityMemory = remember { EnhancedSecurityMemory.on(context) }
    var flareOff by remember { mutableStateOf(flareSession?.enhancedSecurityOn() == true) }
    // The same setting changed on another screen is the person's own choice too.
    fun changedByHand(option: SecurityOption) = securityMemory.changedByHand(option)
    fun connectionOptions() = host.internetOptions.let { o ->
        InternetOptions(o.wakeUps, o.unifiedPushAvailable, o.direct, o.setWakeUps, { changedByHand(SecurityOption.DirectTor); o.setDirect(it) },
            o.directStatus, o.reachedLastHour, o.builtInViaTor, o.setBuiltInViaTor, o.newBuiltInAddress)
    }
    val flareUi = remember { FlareUi() }
    val chatsSnackbar = remember { SnackbarHostState() }
    // A tapped notification about a friend's flare: go to Chats and play what is new, if anything still is.
    if (FlareOpenRequest.requested && flareSession != null) SideEffect {
        FlareOpenRequest.requested = false
        preview = false
        screen = "chats"
        flareUi.openFriends = true
    }
    fun openFlarePage() { flareBack = screen; screen = "flare" }
    val meshLine = if (host.meshEnabled) (when (host.localPeers) { 0 -> "Looking for mesh peers"; 1 -> "1 phone on mesh"; else -> "${host.localPeers} phones on mesh" })
        else if (host.pairingOnly) "Nearby on for pairing"
        else "Mesh is off"
    Box(Modifier.fillMaxSize()) {
    // While Flare covers the app, a screen reader is kept to what is on top.
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk).statusBarsPadding().displayCutoutPadding().imePadding()
        .then(if (flareUi.covering) Modifier.clearAndSetSemantics {} else Modifier)) {
        if (preview) {
            Row(
                Modifier.fillMaxWidth()
                    .background(YapSheetPalette.StageCard)
                    .padding(horizontal = 16.dp, vertical = 2.dp),
                verticalAlignment = androidx.compose.ui.Alignment.CenterVertically
            ) {
                Text("Design preview · Sample data", style = MaterialTheme.typography.labelMedium,
                    color = YapSheetPalette.StageText, modifier = Modifier.weight(1f).padding(vertical = 12.dp))
                TextButton(onClick = { preview = false; screen = "chats" }) { Text("Exit preview", color = Lime) }
            }
        }
        // "Ravi from Anfield Crew wants to be friends": asked once per request; "Not now" leaves it in the group's details.
        var laterFriends by rememberSaveable { mutableStateOf(listOf<String>()) }
        if (!preview) snapshot.friendRequests.firstOrNull { it.incoming && it.state == "waiting" && it.id !in laterFriends }?.let { r ->
            val g = snapshot.groups.firstOrNull { it.id == r.group }
            FriendRequestDialog(
                name = r.name, group = g?.let(::groupName) ?: "your group",
                onAccept = { host.acceptFriend(r.id) },
                onIgnore = { host.ignoreFriend(r.id) },
                onNotNow = { laterFriends = laterFriends + r.id }
            )
        }
        val screens = updateTransition(screen, label = "screen")
        Box(Modifier.weight(1f)) {
            // Every screen has one fixed level (see screenLevel). A higher level is pushed on: its sheet rises while the page behind dims,
            // and going back is the exact reverse (the sheet drops, drawn on top, as the page behind returns). Chats, Network and Settings
            // are siblings and fade. All of it stops when Reduce motion is on in Yap or animations are removed in Android.
            SharedTransitionLayout(Modifier.fillMaxSize()) {
            val sharedScope = this
            screens.AnimatedContent(Modifier.fillMaxSize(), transitionSpec = {
                val move = screenMove(initialState, targetState)
                when {
                    !motion -> EnterTransition.None togetherWith ExitTransition.None
                    move == ScreenMove.Push -> YapMotion.pushIn() togetherWith YapMotion.pageBehind()
                    move == ScreenMove.Pop -> YapMotion.pageReturn() togetherWith YapMotion.popOut()
                    else -> YapMotion.siblingIn() togetherWith YapMotion.siblingOut()
                }.apply { targetContentZIndex = if (move == ScreenMove.Pop) -1f else 1f }
            }) { shown ->
            // The avatar flies between the list and the chat header, and a pushed page's sheet rises from the bottom.
            val sheet = if (motion) sheetMotion(shown, screens.currentState, screens.targetState) else SheetMotion(rises = false, drops = false)
            CompositionLocalProvider(
                LocalSharedTransition provides if (motion) sharedScope else null,
                LocalScreenAnimation provides if (motion) this else null,
                LocalSheetMotion provides sheet
            ) {
            when (shown) {
                "chats" -> ChatsScreen(
                    chats = if (preview) previewChats else realChats,
                    preview = preview,
                    open = { if (!it.startsWith("waiting:")) { if (!preview) host.draft = livePrefs.draft(it); selectedChat = it; screen = "conversation" } },
                    prefs = if (preview) previewPrefs else livePrefs,
                    clearHistory = if (preview) null else ({ ids -> ids.forEach { id -> if (id.startsWith("secure:")) host.clearChat(id.removePrefix("secure:")) else if (id.startsWith("group:")) host.clearGroupChat(id.removePrefix("group:")) } }),
                    markRead = { id -> if (id.startsWith("secure:")) host.markRead(id.removePrefix("secure:")) else if (id.startsWith("group:")) host.markGroupRead(id.removePrefix("group:")) },
                    newChat = { if (preview) { selectedChat = "ravi"; screen = "conversation" } else pair() },
                    pairFirst = !preview && snapshot.contacts.isEmpty() && snapshot.groups.isEmpty(),
                    newGroup = { screen = "group_create" }, joinGroup = { joinGroupFlow() },
                    myName = host.myName, myColour = avatarColour(host.myColour), myPhoto = host.myPhoto, myAvatar = host.myAvatar, meshLine = meshLine,
                    meshActive = host.localPeers > 0,
                    openProfile = { settingsScreen() }, openNetwork = { screen = "network" },
                    flare = flareSession?.let { flareRow(context, it, flareUi, openPage = { openFlarePage() }) },
                    snackbar = chatsSnackbar,
                    dismissWaiting = { host.removeWaiting(it) })
                "conversation" -> {
                    val activePrefs = if (preview) previewPrefs else livePrefs
                    val activeId = chat.id
                    CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) { ConversationScreen(chat, messages, preview, if (secureId != null || inGroup) host.draft else previewDraft,
                    { if (secureId != null || inGroup) host.draft = it else previewDraft = it }, (secureId != null || inGroup) && host.busy,
                    if (secureId != null) secureContact?.phase ?: host.status.takeUnless { it.startsWith("Identity ready") }.orEmpty() else "",
                    // The sample conversations in the design preview never send anything.
                    if (secureId != null) ({ host.send(secureId) }) else if (groupId != null) ({ host.sendGroup(groupId) }) else ({}),
                    back = { back() }, controls = { if (secureId != null) screen = "contact_identity" else if (inGroup) screen = "group" else connections("conversation") },
                    group = { screen = "group" }, details = { selectedMessage = it; screen = "details" },
                    maxBytes = if (secureId != null || inGroup) 4096 else 20,
                    sendEnabled = if (inGroup) !host.locked else secureId == null || secureContact?.ready == true && !host.locked,
                    secure = secureId != null || inGroup, images = host.images,
                    groupMembers = if (inGroup) snapshot.groups.firstOrNull { it.id == groupId }?.members else null,
                    onPhoto = if (secureId != null || inGroup) ({ if (!inspecting) pickPhoto.launch("image/*") }) else null,
                    // The keyboard's permission to read a picture ends when this returns, so the bytes are read now.
                    onPicture = if (secureId != null || inGroup) ({ uri, types ->
                        // Read now: the keyboard's permission to read it ends when this returns. If it offers the GIF in other forms, the smallest that plays is sent.
                        if (!inspecting) sendPicture(chooseRendition(readPictureOptions(context, uri, types)), fromKeyboard = true)
                    }) else null,
                    attach = attach,
                    busyNote = preparingNote,
                    overlay = cameraPreview,
                    onDelete = if (secureId != null) ({ m -> host.deleteMessage(secureId, m.id) }) else if (groupId != null) ({ m -> m.msgId?.let { host.deleteGroupMessage(groupId, it) } }) else null,
                    muted = activeId.isNotEmpty() && activePrefs.isMuted(activeId),
                    onToggleMute = if (activeId.isNotEmpty()) ({ activePrefs.setMuted(listOf(activeId), if (activePrefs.isMuted(activeId)) null else MuteFor.Always) }) else null,
                    openNetwork = { screen = "network" },
                    replyTo = host.replyTo, onReplyChange = { host.replyTo = it },
                    onReact = if (secureId != null || inGroup) ({ m, emoji -> m.msgId?.let { host.react(selectedChat, it, emoji) } }) else null,
                    onForward = if (secureId != null || inGroup) ({ items -> if (items.isNotEmpty()) forwarding = items }) else null) }
                    forwarding?.let { items ->
                        ForwardScreen(realChats, livePrefs.archivedIds(), items.size, { forwarding = null }) { targets ->
                            host.forward(items, targets)
                            forwarding = null
                            if (targets.size == 1) { host.replyTo = null; host.draft = livePrefs.draft(targets[0]); selectedChat = targets[0]; screen = "conversation" }
                            else android.widget.Toast.makeText(context, "Forwarded to ${targets.size} chats", android.widget.Toast.LENGTH_SHORT).show()
                        }
                    }
                }
                "flare" -> flareSession?.let { flare ->
                    FlareScreen(
                        session = flare, meshEnabled = host.meshEnabled, back = { back() },
                        openSecurity = { securityFromFlare = true; settingsPage = "Enhanced security"; screen = "preference" }
                    )
                }
                "network" -> NetworkScreen(
                    preview, reduceMotion, manage = { connections("network") }, back = { back() }, openRelays = { screen = "relays" },
                    meshPeers = host.localPeers, internet = host.internetMessages, meshVisible = host.meshDiscoverable,
                    meshLinks = host.localLinks, myName = host.myName, myColour = avatarColour(host.myColour),
                    myPhoto = host.myPhoto, myAvatar = host.myAvatar,
                    directPhase = host.directStatus.phase,
                    directFriends = host.directReach.mapNotNull { reach ->
                        snapshot.contacts.firstOrNull { it.id == reach.contact }?.let { DirectFriendLine(it.name, snapshot.avatars[it.id]?.let { h -> host.images[h] }, reach) }
                    }
                )
                "settings" -> SettingsScreen(
                    open = { securityFromFlare = false; settingsPage = it; screen = "preference" },
                    back = { back() },
                    preview = if (host.offerDesignPreview) ({ preview = true; selectedChat = "ravi"; screen = "chats" }) else null,
                    inPreview = preview,
                    myName = host.myName, myColour = avatarColour(host.myColour), myPhoto = host.myPhoto, myAvatar = host.myAvatar,
                    openProfile = { screen = "profile" },
                    addFriend = if (preview) null else ({ pair() }),
                    openFlare = if (!preview && FlareAvailability.tabShown && flareSession != null) ({ openFlarePage() }) else null
                )
                "preference" -> when {
                    !preview && settingsPage == "Privacy & identity" -> SecureIdentityContent(snapshot.identity, host.locked, host.status, host::reopen, back = { back() })
                    !preview && settingsPage == "Data & storage" -> SecureStorageContent(
                        openBackup = { screen = "backup" }, backupSummary = when (host.backup.mode) { BackupMode.Off -> "Off"; BackupMode.Easy -> "Easy"; BackupMode.Strict -> "Strict" },
                        historyCount = snapshot.history.size, queuedCount = snapshot.queued, relayQueuedCount = host.relayQueued,
                        locked = host.locked, status = host.status, retry = host::retry, clearHistory = host::clearHistory, back = { back() },
                        attachmentLimit = snapshot.attachmentLimit, attachmentUsed = snapshot.attachmentUsed,
                        attachmentRefused = snapshot.attachmentRefused, setAttachmentLimit = host::setAttachmentLimit
                    )
                    !preview && settingsPage == "Network & connections" -> SecureConnectionsContent(
                        localLinks = host.localLinks, localPeers = host.localPeers,
                        meshEnabled = host.meshEnabled, pairingOnly = host.pairingOnly, locked = host.locked, identity = snapshot.identity,
                                                route = snapshot.route, status = host.status, enableMesh = host::discoverMesh,
                        reopen = host::reopen, disableMesh = host::disableMesh, 
                        internetMessages = host.internetMessages, setInternetMessages = host::switchInternetMessages, internetOptions = connectionOptions(), openWakeUps = { connectionsSub("wakeups") }, openAdvanced = { connectionsSub("advanced_connections") }, back = { back() }
                    )
                    !preview && settingsPage == "Enhanced security" -> EnhancedSecurityContent(
                        appLockEnabled = host.appLockEnabled, appLockUnavailable = host.appLockUnavailable, onAppLock = host::setAppLock,
                        hideNames = snapshot.hideNames, onHideNames = host::setHideNames,
                        showText = host.showText, onShowText = { host.showText = it },
                        options = host.internetOptions, locked = host.locked,
                        openIdentity = { identityFromSecurity = true; settingsPage = "Privacy & identity" },
                        back = { back() },
                        flareOff = if (flareSession != null) flareOff else null,
                        onFlareOff = { off -> flareSession?.let { flareOff = off; FlareRuntime.setEnhanced(context, off, it) } },
                        flaresHeld = { flareSession?.holdsFlares() == true },
                        memory = securityMemory
                    )
                    !preview && settingsPage == "About Yap" -> AboutMessagingScreen(licences = { screen = "licences" }, back = { back() })
                    else -> PreferenceScreen(settingsPage, preview, reduceMotion,
                        { host.updateReduceMotion(it) }, back = { back() }, network = { connections("settings") },
                        appLockEnabled = host.appLockEnabled, appLockUnavailable = host.appLockUnavailable,
                        onAppLock = { changedByHand(SecurityOption.AppLock); host.setAppLock(it) },
                        hideNames = snapshot.hideNames, onHideNames = { changedByHand(SecurityOption.HideNames); host.setHideNames(it) },
                        messageAlerts = host.messageAlerts, onMessageAlerts = { host.messageAlerts = it },
                        joinAlerts = host.joinAlerts, onJoinAlerts = { host.joinAlerts = it },
                        showText = host.showText, onShowText = { changedByHand(SecurityOption.HideText); host.showText = it },
                        darkMode = darkTheme, onDarkMode = host::updateDarkMode)
                }
                "backup" -> BackupPage(host.backup, back = { back() })
                "connections" -> SecureConnectionsContent(
                    localLinks = host.localLinks, localPeers = host.localPeers,
                    meshEnabled = host.meshEnabled, pairingOnly = host.pairingOnly, locked = host.locked, identity = snapshot.identity,
                                        route = snapshot.route, status = host.status, enableMesh = host::discoverMesh,
                    reopen = host::reopen, disableMesh = host::disableMesh, 
                    internetMessages = host.internetMessages, setInternetMessages = host::switchInternetMessages, internetOptions = connectionOptions(), openWakeUps = { connectionsSub("wakeups") }, openAdvanced = { connectionsSub("advanced_connections") }, back = { back() }
                )
                "group_invite" -> run {
                    val id = inviteGroupId.ifEmpty { null }
                    val group = snapshot.groups.firstOrNull { it.id == id }
                    val code = host.rememberPairingCodeState(joinGroup = false, inviteGroup = id)
                    val received = snapshot.joins.any { it.inviter && it.state == "request_received" }
                    GroupInviteScreen(
                        group = group,
                        groupPhoto = group?.info?.photoHash?.let { host.groupImages[it] },
                        code = code,
                        locked = host.locked,
                        received = received,
                        status = host.status,
                        scan = host::scan,
                        tapRead = host::tapRead,
                        onLetIn = { proposal -> group?.let { host.admitJoin(it.id, proposal) } },
                        back = { back() },
                        requester = snapshot.joins.lastOrNull { it.inviter && it.state == "request_received" }?.name
                    )
                }
                "group_join" -> run {
                    val code = host.rememberPairingCodeState(joinGroup = true, inviteGroup = null)
                    val join = snapshot.joins.firstOrNull { !it.inviter }
                    LaunchedEffect(snapshot.hideNames) {
                        if (snapshot.hideNames && host.joinGroupName.isBlank()) host.joinGroupName = FriendlyName.make()
                    }
                    GroupJoinScreen(
                        code = code,
                        locked = host.locked,
                        hideNames = snapshot.hideNames,
                        joinGroupName = host.joinGroupName,
                        onJoinGroupName = { host.joinGroupName = it },
                        join = join,
                        status = host.status,
                        scan = host::scan,
                        onSendJoinRequest = host::sendJoinRequest,
                        tapRead = host::tapRead,
                        back = { back() }
                    )
                }
                "pairing" -> run {
                    val code = host.rememberPairingCodeState(joinGroup = false, inviteGroup = null)
                    PairingScreen(
                        code = code,
                        locked = host.locked,
                        searching = host.searching,
                        identity = snapshot.identity,
                        status = host.status,
                        scan = host::scan,
                        importPairing = host::importPairing,
                        tapRead = host::tapRead,
                        back = { back() },
                        openChat = { id ->
                            val chat = "secure:$id"; host.endPairingFlows(); host.draft = livePrefs.draft(chat); selectedChat = chat; screen = "conversation"
                        }
                    )
                }
                "profile" -> {
                    if (profileStoreForLive != null) {
                        ProfileScreen(profileStoreForLive, snapshot.identity, back = { back() })
                    } else {
                        ProfileContent(
                            name = host.myName,
                            colour = host.myColour,
                            avatar = host.myAvatar,
                            reduceMotion = host.reduceMotion,
                            photo = host.myPhoto,
                            photoSaving = host.myPhotoSaving,
                            photoError = host.myPhotoError,
                            fingerprint = snapshot.identity,
                            onSaveProfile = host::saveProfile,
                            onPickPhoto = { showProfileAvatarSheet = false },
                            onRemovePhoto = host::removeProfilePhoto,
                            back = { back() },
                            showAvatarSheet = showProfileAvatarSheet,
                            onShowAvatarSheet = { showProfileAvatarSheet = it }
                        )
                    }
                }
                "contact_identity" -> CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) {
                    SecureContactContent(
                        contact = secureContact,
                        share = host::share,
                        retireContact = host::retire,
                        clearChat = host::clearChat,
                        media = secureContact?.let { c -> snapshot.history.filter { it.contact == c.id }.map { it.message } }.orEmpty(),
                        images = host.images,
                        back = { back() }
                    )
                }
                "licences" -> MessagingLicencesScreen(back = { back() })
                "relays" -> RelaysPage(back = { back() })
                "wakeups" -> WakeUpsPage(host.internetOptions, host.locked, back = { back() })
                "advanced_connections" -> AdvancedConnectionsPage(host.status, host.locked, back = { back() })
                "details" -> messages.firstOrNull { it.id == selectedMessage }?.let { MessageDetailsScreen(it, preview) { back() } }
                    ?: MissingMessageScreen { back() }
                "group_edit" -> {
                    val group = snapshot.groups.firstOrNull { it.id == groupId }
                    EditGroupContent(
                        group = group,
                        groupPhoto = group?.info?.photoHash?.let { host.groupImages[it] },
                        locked = host.locked,
                        onSave = { name, description, newPhoto, removed ->
                            if (group != null) host.setGroupInfo(group.id, name, description, newPhoto, removed)
                        },
                        back = { back() }
                    )
                }
                "group_create" -> GroupCreateContent(
                    hideNames = snapshot.hideNames,
                    locked = host.locked,
                    createdGroup = host.createdGroup,
                    onClearCreatedGroup = host::clearCreatedGroup,
                    status = host.status,
                    onCreateGroup = { name, description, photo, myName -> host.createGroup(false, name, description, photo, myName) },
                    back = { back() },
                    invite = { inviteTo(it) }
                )
                "group_settings" -> {
                    val group = snapshot.groups.firstOrNull { it.id == groupId }
                    GroupSettingsScreenContent(
                        group = group,
                        back = { back() },
                        onChangeSettings = { obj -> group?.let { host.changeSettings(it.id, obj) } },
                        onProposeSettings = { obj -> group?.let { host.proposeSettings(it.id, obj) } },
                        onVoteSettings = { proposal -> group?.let { host.voteSettings(it.id, proposal) } }
                    )
                }
                "group" -> if (inGroup) CompositionLocalProvider(LocalAttachmentActions provides attachmentActions) {
                    val group = snapshot.groups.firstOrNull { it.id == groupId }
                    RealGroupDetailsContent(
                        group = group,
                        groupPhoto = group?.info?.photoHash?.let { host.groupImages[it] },
                        hideNames = snapshot.hideNames,
                        messages = group?.let { snapshot.groupChats[it.id].orEmpty() }.orEmpty(),
                        images = host.images,
                        back = { back() },
                        message = { screen = "conversation" },
                        invite = { inviteTo(it) },
                        edit = { screen = "group_edit" },
                        openSettings = { screen = "group_settings" },
                        onApproveJoin = { proposal -> group?.let { host.approveJoin(it.id, proposal) } },
                        onAdmitJoin = { proposal -> group?.let { host.admitJoin(it.id, proposal) } },
                        onVoteRemoval = { proposal -> group?.let { host.voteRemoval(it.id, proposal) } },
                        onProposeRemoval = { key -> group?.let { host.proposeRemoval(it.id, key) } },
                        onSetAdmin = { key, admin -> group?.let { host.setAdmin(it.id, key, admin) } },
                        friendRequests = snapshot.friendRequests,
                        onAddFriend = { key -> group?.let { host.requestFriend(it.id, key) } },
                        onAcceptFriend = host::acceptFriend,
                        onChangeSettings = { obj -> group?.let { host.changeSettings(it.id, obj) } },
                        onProposeSettings = { obj -> group?.let { host.proposeSettings(it.id, obj) } },
                        onVoteSettings = { proposal -> group?.let { host.voteSettings(it.id, proposal) } },
                        onSetGroupName = { name -> group?.let { host.setGroupName(it.id, name) } },
                        onClearGroupChat = { group?.let { host.clearGroupChat(it.id) } },
                        onLeaveGroup = { group?.let { host.leaveGroup(it.id) } },
                        onLeaveGroupHere = { group?.let { host.leaveGroupHere(it.id) } }
                    )
                } else GroupDetailsScreen(chat, back = { back() }, message = { screen = "conversation" })
            }
            }
            }
            }
        }
        // The sheet carries on behind the gesture bar instead of stopping above it. While a screen is moving, this strip matches the page
        // behind it (dimmed) so no white band flashes under the moving sheet, then settles to the sheet's white.
        val moving = motion && screens.currentState != screens.targetState
        val strip by androidx.compose.animation.animateColorAsState(
            if (moving) androidx.compose.ui.graphics.lerp(YapSheetPalette.StageInk, YapSheetPalette.SheetWhite, YapMotion.BehindAlpha) else YapSheetPalette.SheetWhite,
            animationSpec = if (moving) YapMotion.enterTween(YapMotion.Quick) else YapMotion.enterTween(YapMotion.Page),
            label = "gesture bar strip"
        )
        Spacer(Modifier.fillMaxWidth().background(strip).windowInsetsBottomHeight(WindowInsets.navigationBars))
    }
    if (flareSession != null) FlareOverlays(
        ui = flareUi, session = flareSession, meshEnabled = host.meshEnabled,
        // A friend's flare can open that friend's chat only when they are a real contact on this phone.
        friendChat = { id -> realChats.firstOrNull { it.id == "secure:$id" } },
        reply = { post -> host.draft = livePrefs.draft("secure:${post.posterId}"); selectedChat = "secure:${post.posterId}"; screen = "conversation" },
        say = { message -> scope.launch { chatsSnackbar.currentSnackbarData?.dismiss(); chatsSnackbar.showSnackbar(message) } },
        myAvatar = { size -> YapAvatar(host.myName, size = size, tint = avatarColour(host.myColour), photo = host.myPhoto, avatar = host.myAvatar) },
        friends = flareFriends(snapshot.contacts) { avatarOf(it) },
        postToFriends = { kind, data, to, done -> host.postFriendsFlare(kind, data, to, done) },
        postNearby = { kind, data, captured, done -> host.postNearbyFlare(kind, data, captured, done) },
        mayOpenFromNotification = { screen == "chats" }
    )
    }
    }
    }
    }
    }
}

/** For captions waiting their turn. It outlives the screen, so leaving the chat or locking the app drops none. */
private val captionScope by lazy { MainScope() }

/**
 * Sends [text] to one chat as an ordinary message once no other is being saved ([YapAppHost.send] does nothing while one is),
 * leaving the typed draft and any newer pending reply as they were. SecureModel.sendReply need not wait, but it drops the quote.
 */
private fun sendWhenFree(host: YapAppHost, id: String, group: Boolean, text: String, reply: ReplyTarget?) {
    captionScope.launch {
        snapshotFlow { host.busy }.first { !it }
        val typed = host.draft
        val pending = host.replyTo
        host.draft = text
        host.replyTo = reply
        if (group) host.sendGroup(id) else host.send(id)
        host.draft = typed
        host.replyTo = pending.takeIf { it != reply }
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

internal class PreviewAppHost(initialOnboarded: Boolean) : YapAppHost {
    private val now = 1_760_000_000_000L
    override var onboarded by mutableStateOf(initialOnboarded)
    override var myName by mutableStateOf(if (initialOnboarded) "Alex" else "")
    override var myColour by mutableIntStateOf(0)
    override var myAvatar by mutableStateOf<AvatarSpec?>(SampleAvatars[2])
    override val myPhoto: ImageBitmap? = null
    override val myPhotoSaving = false
    override val myPhotoError = ""
    override var reduceMotion by mutableStateOf(false)
    override fun updateReduceMotion(enabled: Boolean) { reduceMotion = enabled }
    override var darkModeOverride by mutableStateOf<Boolean?>(null)
    override fun updateDarkMode(enabled: Boolean) { darkModeOverride = enabled }
    override fun saveProfile(name: String, colour: Int, avatar: AvatarSpec?) {
        myName = name; myColour = colour; myAvatar = avatar
    }
    override fun finishOnboarding(name: String, colour: Int, avatar: AvatarSpec?) {
        saveProfile(name, colour, avatar); onboarded = true
    }
    override fun removeProfilePhoto() {}

    override var snapshot by mutableStateOf(
        SecureSnapshot(
            identity = "A1B2C3D4E5F60718293A4B5C6D7E8F9011223344556677889900AABBCCDDEEFF",
            route = "preview-mailbox-token",
            offer = PairOffer("yap://pair/preview-live-offer", 60_000L, false),
            contacts = listOf(
                SecureContact("ravi", "Ravi", true, "Paired · Nearby ready", "9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA9876543210FEDCBA", "ravi-route", unread = 0),
                SecureContact("maya", "Maya", true, "Paired · Relay & mesh", "11223344556677889900AABBCCDDEEFF11223344556677889900AABBCCDDEEFF", "maya-route", unread = 1)
            ),
            history = listOf(
                SecureHistory("ravi", ChatMessage(false, "Are you still around Anfield?", id = 1L, createdAt = now - 360_000L, secure = true)),
                SecureHistory("ravi", ChatMessage(true, "Yeah, just left the shop.", id = 2L, createdAt = now - 240_000L, acknowledgedAt = now - 230_000L, recipientReceiptAt = now - 220_000L, secure = true)),
                SecureHistory("ravi", ChatMessage(true, "Meeting at the café?", id = 3L, createdAt = now - 60_000L, acknowledgedAt = now - 45_000L, secure = true)),
                SecureHistory("maya", ChatMessage(false, "Sent you the route map.", id = 4L, createdAt = now - 120_000L, secure = true))
            ),
            queued = 1,
            waiting = listOf(WaitingGroup("cycling", now - 300_000L)),
            groups = listOf(
                SecureGroup(
                    id = "anfield",
                    members = 5,
                    member = true,
                    me = "k1",
                    info = GroupInfoView(name = "Anfield Crew", description = "Match day plans and lift shares."),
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
                    canTurnOnCollective = true
                ),
                SecureGroup(
                    id = "design",
                    members = 3,
                    member = true,
                    me = "k1",
                    info = GroupInfoView(name = "Design Circle", description = "UI polish and accessibility notes."),
                    canEditInfo = true,
                    people = listOf(
                        GroupPerson("k1", "You", "superadmin", me = true),
                        GroupPerson("k6", "Arjun", "member", me = false, canMakeAdmin = true),
                        GroupPerson("k4", "Maya", "member", me = false, canMakeAdmin = true)
                    )
                )
            ),
            groupChats = mapOf(
                "anfield" to listOf(
                    ChatMessage(false, "Meet outside the main gate at 6?", id = 11L, createdAt = now - 300_000L, sender = "Priya", group = true),
                    ChatMessage(true, "Sounds good, bringing the banner.", id = 12L, createdAt = now - 180_000L, acknowledgedAt = now - 160_000L, group = true),
                    ChatMessage(false, "On my way now.", id = 13L, createdAt = now - 60_000L, sender = "Ravi", group = true)
                ),
                "design" to listOf(
                    ChatMessage(false, "Updated the layout.", id = 21L, createdAt = now - 86_400_000L, sender = "Arjun", group = true)
                )
            ),
            attachmentLimit = 5L * 1024 * 1024 * 1024,
            attachmentUsed = 12L * 1024 * 1024,
            groupUnread = mapOf("anfield" to 2)
        )
    )
    override val images = mutableStateMapOf<String, ImageBitmap>()
    override val groupImages = mutableStateMapOf<String, ImageBitmap>()
    override var draft by mutableStateOf("")
    override var replyTo by mutableStateOf<ReplyTarget?>(null)
    override fun react(chat: String, msgId: String, emoji: String) {}
    override fun forward(items: List<ChatMessage>, targets: List<String>) {}
    override var busy by mutableStateOf(false)
    /** The chats a picture was sent to, for the tests. */
    val photoTargets = mutableListOf<String>()
    override val locked = false
    override val searching = false
    override val status = "Identity ready"
    override var meshEnabled by mutableStateOf(true)
    override var localPeers by mutableIntStateOf(2)
    override var localLinks by mutableStateOf(listOf(MeshLink.BLUETOOTH, MeshLink.WIFI_AWARE))
    override var meshDiscoverable by mutableStateOf(true)
    override var internetMessages by mutableStateOf(true)
    override fun switchInternetMessages(on: Boolean) { internetMessages = on }
    override val internetOptions get() = InternetOptions.None
    override val directReach: List<DirectReach> get() = emptyList()
    override val directStatus: DirectStatus get() = DirectStatus(DirectPhase.Off)
    override val relayQueued = 0
    override var createdGroup by mutableStateOf<String?>(null)
    override fun clearCreatedGroup() { createdGroup = null }
    override var joinGroupName by mutableStateOf("")

    override var appLockEnabled by mutableStateOf(false)
    override val appLockUnavailable: String? = null
    override fun setAppLock(enabled: Boolean) { appLockEnabled = enabled }

    override var messageAlerts by mutableStateOf(true)
    override var joinAlerts by mutableStateOf(true)
    override var showText by mutableStateOf(false)
    override val livePrefs = ChatPrefs()
    override val offerDesignPreview = false

    private var nextMessageId = 100L
    private var notice by mutableStateOf<String?>(null)

    @Composable
    override fun rememberPairingCodeState(joinGroup: Boolean, inviteGroup: String?) =
        PairingCode(snapshot.offer, 42_000L, emptyList())

    @Composable
    override fun rememberAttachments(target: String?, inGroup: Boolean) =
        remember {
            AttachmentActions(
                pickFile = {},
                sendVoice = { _, _ -> },
                export = { _, done -> done(null) },
                notice = notice,
                dismissNotice = { notice = null },
                setNotice = { notice = it }
            )
        }

    override fun discoverMesh() { meshEnabled = true; meshDiscoverable = true }
    override fun scan() {}
    override fun tapRead(text: String) {}
    override fun share(text: String) {}
    override fun beginPairing() {}
    override fun beginGroupInvite(group: String) {}
    override fun beginGroupJoin() {}
    override fun endPairingFlows() {}
    override fun send(contactId: String) {
        val text = draft.trim()
        if (text.isEmpty() || busy) return
        val ts = System.currentTimeMillis()
        snapshot = snapshot.copy(
            history = snapshot.history + SecureHistory(contactId, ChatMessage(true, text, id = nextMessageId++, createdAt = ts, acknowledgedAt = ts, secure = true,
                replyTo = replyTo?.msgId, replyQuote = replyTo?.quote))
        )
        draft = ""
        replyTo = null
    }
    override fun sendGroup(groupId: String) {
        val text = draft.trim()
        if (text.isEmpty() || busy) return
        val ts = System.currentTimeMillis()
        val list = snapshot.groupChats[groupId].orEmpty() + ChatMessage(true, text, id = nextMessageId++, createdAt = ts, acknowledgedAt = ts, group = true, msgId = "sent-$ts")
        snapshot = snapshot.copy(groupChats = snapshot.groupChats + (groupId to list))
        draft = ""
    }
    override fun sendPhoto(targetId: String, jpeg: ByteArray, group: Boolean) { photoTargets += targetId }
    override fun deleteMessage(contactId: String, messageId: Long) {
        snapshot = snapshot.copy(history = snapshot.history.filterNot { it.contact == contactId && it.message.id == messageId })
    }
    override fun deleteGroupMessage(groupId: String, msgId: String) {
        val list = snapshot.groupChats[groupId].orEmpty().filterNot { it.msgId == msgId }
        snapshot = snapshot.copy(groupChats = snapshot.groupChats + (groupId to list))
    }
    override fun markRead(contactId: String) {
        snapshot = snapshot.copy(contacts = snapshot.contacts.map { if (it.id == contactId) it.copy(unread = 0) else it })
    }
    override fun markGroupRead(groupId: String) {
        snapshot = snapshot.copy(groupUnread = snapshot.groupUnread - groupId)
    }
    override fun clearChat(contactId: String) {
        snapshot = snapshot.copy(history = snapshot.history.filterNot { it.contact == contactId })
    }
    override fun clearGroupChat(groupId: String) {
        snapshot = snapshot.copy(groupChats = snapshot.groupChats - groupId)
    }
    override fun removeWaiting(groupId: String) {
        snapshot = snapshot.copy(waiting = snapshot.waiting.filterNot { it.group == groupId })
    }
    override fun setHideNames(hide: Boolean) { snapshot = snapshot.copy(hideNames = hide) }
    override fun reopen() {}
    override fun disableMesh() { meshEnabled = false; meshDiscoverable = false; localPeers = 0; localLinks = emptyList() }
    override fun retry() {}
    override fun clearHistory() { snapshot = snapshot.copy(history = emptyList(), groupChats = emptyMap()) }
    override fun setAttachmentLimit(limit: Long) { snapshot = snapshot.copy(attachmentLimit = limit) }
    override fun retire(contactId: String) {
        snapshot = snapshot.copy(contacts = snapshot.contacts.filterNot { it.id == contactId })
        clearChat(contactId)
    }
    override fun importPairing(qr: String, name: String) {}
    override fun createGroup(collective: Boolean, name: String, description: String, photo: ByteArray?, myName: String) {
        val id = "group-${snapshot.groups.size + 1}"
        val group = SecureGroup(
            id = id, members = 1, member = true, me = "k1", collective = collective,
            info = GroupInfoView(name = name, description = description),
            canEditInfo = true, people = listOf(GroupPerson("k1", myName.ifBlank { "You" }, "superadmin", me = true)),
            myRole = "superadmin", canChangeSettings = true, canTurnOnCollective = true
        )
        snapshot = snapshot.copy(groups = snapshot.groups + group)
        createdGroup = id
    }
    override fun sendJoinRequest(attempt: String) {}
    override fun approveJoin(groupId: String, proposal: String) {}
    override fun admitJoin(groupId: String, proposal: String) {}
    override fun voteRemoval(groupId: String, proposal: String) {}
    override fun proposeRemoval(groupId: String, key: String) {}
    override fun setAdmin(groupId: String, key: String, admin: Boolean) {}
    override fun requestFriend(groupId: String, key: String) {}
    override fun acceptFriend(request: String) {}
    override fun ignoreFriend(request: String) {}
    override fun changeSettings(groupId: String, obj: JSONObject) {}
    override fun proposeSettings(groupId: String, obj: JSONObject) {}
    override fun voteSettings(groupId: String, proposal: String) {}
    override fun setGroupName(groupId: String, name: String) {
        snapshot = snapshot.copy(groups = snapshot.groups.map { if (it.id == groupId) it.copy(myName = name) else it })
    }
    override fun leaveGroup(groupId: String) {
        snapshot = snapshot.copy(groups = snapshot.groups.map { if (it.id == groupId) it.copy(member = false) else it })
    }
    override fun leaveGroupHere(groupId: String) {
        snapshot = snapshot.copy(groups = snapshot.groups.filterNot { it.id == groupId })
    }
    override fun setGroupInfo(groupId: String, name: String, description: String, newPhoto: ByteArray?, removed: Boolean) {
        snapshot = snapshot.copy(groups = snapshot.groups.map {
            if (it.id == groupId) it.copy(info = it.info.copy(name = name, description = description)) else it
        })
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun YapAppPreview() {
    val host = remember { PreviewAppHost(initialOnboarded = true) }
    YapTheme {
        YapAppContent(host = host, initialScreen = "chats", initialSelectedChat = "secure:ravi")
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun YapAppOnboardingPreview() {
    val host = remember { PreviewAppHost(initialOnboarded = false) }
    YapTheme {
        YapAppContent(host = host, initialScreen = "chats", initialSelectedChat = "secure:ravi")
    }
}
