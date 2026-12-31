package org.yapmessenger.app

import android.Manifest
import android.app.Application
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Executors
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

internal data class SecureContact(val id: String, val name: String, val ready: Boolean, val phase: String, val fingerprint: String, val route: String, val unread: Int = 0,
    /** The group a friend request came through; null for a friend added in person. */
    val through: String? = null,
    /** Restored from a backup and waiting for the friend's phone to answer (profile backup). */
    val reconnecting: Boolean = false,
    /** Restored from a backup, but this friend has to be scanned again in person. */
    val needsScan: Boolean = false)
/**
 * A friend request sent or received through a group. [peer] is the member key; [name] is the name their phone sent
 * (empty until they answer one this phone sent). [state]: requested, waiting, accepted, done, ignored, failed, expired.
 */
internal data class FriendRequestView(val id: String, val peer: String, val name: String, val group: String, val incoming: Boolean, val state: String)
internal fun parseFriendRequests(items: org.json.JSONArray?): List<FriendRequestView> = items?.let { list -> (0 until list.length()).map { i ->
    list.getJSONObject(i).let { FriendRequestView(it.getString("id"), it.getString("peer"), it.optString("name"), it.optString("group"), it.optBoolean("incoming"), it.optString("state")) } } }.orEmpty()
/** A group this person asked to join and has not been let into yet (the chat list shows "Waiting to be let in"). */
/** What a restore brings back for the screens to apply: the name, and the chat settings the backup held. */
internal data class RestoredProfile(val name: String, val settings: JSONObject?)
internal data class WaitingGroup(val group: String, val since: Long)
/** A group join in progress on a pairing link; `state` is the engine's word for where it is. */
internal data class GroupJoinView(val attempt: String, val inviter: Boolean, val state: String, val group: String?, val name: String? = null)
/** A string field, or null when it is absent, JSON null or empty: `optString` would turn null into the text "null". */
internal fun JSONObject.text(key: String): String? = if (isNull(key)) null else optString(key).takeIf { it.isNotEmpty() && it != "null" }

/** The engine's list of groups, with each group's open removal votes and join requests. */
internal fun parseGroups(items: org.json.JSONArray?): List<SecureGroup> = items?.let { list -> (0 until list.length()).map { i ->
    list.getJSONObject(i).let { SecureGroup(it.getString("id"), it.getInt("members"), it.getBoolean("member"),
        it.optJSONArray("keys")?.let { k -> (0 until k.length()).map { j -> k.getString(j) } }.orEmpty(), it.optString("me"), it.optBoolean("collective"),
        it.optLong("window_ms"),
        it.optJSONArray("removals")?.let { r -> (0 until r.length()).map { j -> r.getJSONObject(j).let { x ->
            GroupRemoval(x.getString("proposal"), x.getString("target"), x.getInt("supporters"), x.getInt("threshold"), x.getBoolean("voted")) } } }.orEmpty(),
        it.optJSONArray("requests")?.let { r -> (0 until r.length()).map { j -> r.getJSONObject(j).let { x ->
            GroupRequest(x.getString("proposal"), x.getString("candidate"), x.getString("sponsor"), x.getInt("approvals"), x.getBoolean("approved_by_me"), x.getBoolean("mine")) } } }.orEmpty(),
        parseGroupInfo(it.optJSONObject("info")), it.optBoolean("can_edit_info"),
        it.optJSONArray("people")?.let { p -> (0 until p.length()).map { j -> p.getJSONObject(j).let { x ->
            GroupPerson(x.getString("key"), x.optString("name", "Member"), x.optString("role", "member"), x.optBoolean("me"),
                x.optBoolean("can_make_admin"), x.optBoolean("can_remove_admin"), x.optBoolean("friend")) } } }.orEmpty(),
        parseSettings(it.optJSONObject("settings")), it.optString("my_role", "member"), it.optBoolean("can_change_settings"),
        it.optBoolean("can_turn_on_collective"), it.optBoolean("can_vote_settings"),
        it.optJSONArray("settings_votes")?.let { v -> (0 until v.length()).map { j -> v.getJSONObject(j).let { x ->
            GroupSettingsVote(x.getString("proposal"), parseSettings(x.optJSONObject("settings")), x.optInt("supporters"), x.optInt("threshold"),
                x.optBoolean("voted"), x.optBoolean("can_vote")) } } }.orEmpty(),
        it.text("my_name")) } } }.orEmpty()

internal fun parseSettings(o: JSONObject?): GroupSettings = if (o == null) GroupSettings() else GroupSettings(
    o.optBoolean("independent_approval"), o.optBoolean("group_revoking"), o.optBoolean("group_scramble"), o.optBoolean("rejection_review"), o.optInt("minutes", 5))

internal fun parseGroupInfo(o: JSONObject?): GroupInfoView = if (o == null) GroupInfoView() else GroupInfoView(
    o.text("name"), o.optString("description"),
    o.optJSONObject("photo")?.getString("hash"), o.optJSONObject("photo")?.optLong("size") ?: 0, o.optJSONObject("photo")?.optBoolean("have") ?: false,
    o.optJSONArray("changes")?.let { c -> (0 until c.length()).map { j -> c.getJSONObject(j).let { x ->
        GroupInfoChange(x.getString("event"), x.optLong("at"), x.getString("author"), x.optString("author_name", "Former member"), x.getBoolean("mine"), x.text("name"), if (x.isNull("description")) null else x.optString("description"), x.optBoolean("photo_changed")) } } }.orEmpty())


/** A group this phone belongs to (or has the log of). */
internal data class SecureGroup(val id: String, val members: Int, val member: Boolean, val keys: List<String> = emptyList(), val me: String = "", val collective: Boolean = false,
    val windowMs: Long = 0, val removals: List<GroupRemoval> = emptyList(), val requests: List<GroupRequest> = emptyList(),
    val info: GroupInfoView = GroupInfoView(), val canEditInfo: Boolean = false, val people: List<GroupPerson> = emptyList(),
    val settings: GroupSettings = GroupSettings(), val myRole: String = "member", val canChangeSettings: Boolean = false,
    val canTurnOnCollective: Boolean = false, val canVoteSettings: Boolean = false, val settingsVotes: List<GroupSettingsVote> = emptyList(),
    /** The name this phone uses in the group when it is not the screen name (only set while real names are hidden or after an edit). */
    val myName: String? = null) {
    /** The name to show for a member key; a key that is not a current member is never shown as a key. */
    fun nameOf(key: String): String = people.firstOrNull { it.key == key }?.name ?: "Former member"
}
/** A current member as the group shows them: the name, the role ("superadmin", "admin", "member") and whether it is this phone. */
internal data class GroupPerson(val key: String, val name: String, val role: String, val me: Boolean,
    val canMakeAdmin: Boolean = false, val canRemoveAdmin: Boolean = false,
    /** Already a friend of this phone. */
    val friend: Boolean = false)
/** The toolkit settings a group has now (group mechanics §3). [rejectionReview] is what makes a group a collective. */
internal data class GroupSettings(val independentApproval: Boolean = false, val groupRevoking: Boolean = false, val groupScramble: Boolean = false,
    val rejectionReview: Boolean = false, val minutes: Int = 5)
/** A collective's open vote on new settings. */
internal data class GroupSettingsVote(val proposal: String, val settings: GroupSettings, val supporters: Int, val threshold: Int, val voted: Boolean, val canVote: Boolean)

/** A group's name, description and picture as its log says. [name] is null until the first info arrives. */
internal data class GroupInfoView(val name: String? = null, val description: String = "", val photoHash: String? = null, val photoSize: Long = 0,
    val photoHave: Boolean = false, val changes: List<GroupInfoChange> = emptyList())
/** One change to the info, for a line in the chat. A field is non-null only when the change altered it. */
internal data class GroupInfoChange(val event: String, val at: Long, val author: String, val authorName: String, val mine: Boolean, val name: String?, val description: String?, val photoChanged: Boolean)

/** A removal vote still open: who it is about, how many have voted and how many are needed. */
internal data class GroupRemoval(val proposal: String, val target: String, val supporters: Int, val threshold: Int, val voted: Boolean)
/** Someone's request to join that still waits for an admission. */
internal data class GroupRequest(val proposal: String, val candidate: String, val sponsor: String, val approvals: Int, val approvedByMe: Boolean, val mine: Boolean)
internal data class PairOffer(val qr: String, val expires: Long, val reserved: Boolean)
internal data class SecureHistory(val contact: String, val message: ChatMessage)
internal data class SecureSnapshot(val identity: String = "", val route: String = "", val offer: PairOffer? = null,
    val contacts: List<SecureContact> = emptyList(), val history: List<SecureHistory> = emptyList(), val queued: Int = 0,
    val waiting: List<WaitingGroup> = emptyList(), val joins: List<GroupJoinView> = emptyList(),
    val groups: List<SecureGroup> = emptyList(), val groupChats: Map<String, List<ChatMessage>> = emptyMap(),
    /** For each contact, the attachment that holds their profile photo (sent after pairing). */
    val avatars: Map<String, String> = emptyMap(),
    /** "Hide my real name in groups" is on (Enhanced security). */
    val hideNames: Boolean = false,
    /** The attachment storage limit, what is charged against it, and how many incoming attachments were not kept for lack of room. */
    val attachmentLimit: Long = 0, val attachmentUsed: Long = 0, val attachmentRefused: Int = 0,
    /** Unread received messages per group (from the engine). */
    val groupUnread: Map<String, Int> = emptyMap(),
    /** Friend requests sent and received through groups. */
    val friendRequests: List<FriendRequestView> = emptyList())

/** Admission happens BEFORE enqueueing potentially expensive JNI work. */
internal class AdmissionGate(private val maximum: Int, private val maximumBytes: Int, private val elapsed: () -> Long = SystemClock::elapsedRealtime) {
    private var start = elapsed(); private var count = 0; private var bytes = 0
    @Synchronized fun allow(size: Int): Boolean {
        val now = elapsed()
        if (now - start >= 60_000) { start = now; count = 0; bytes = 0 }
        if (size < 0 || count >= maximum || size > maximumBytes - bytes) return false
        count++; bytes += size; return true
    }
}
private object EndpointAdmission {
    val crypto = AdmissionGate(120, 2 * 1024 * 1024)
    /** Noise handshake and pairing data frames (about 8 per pairing, one bundle). `PAIR_FIND` costs no crypto and is not gated here. */
    val pairing = AdmissionGate(32, 128 * 1024)
    private val sources = LinkedHashMap<String, Pair<Long, AdmissionGate>>()
    @Synchronized fun packet(source: String, size: Int): Boolean {
        val now = SystemClock.elapsedRealtime()
        sources.entries.removeAll { now - it.value.first >= 60_000 }
        if (!sources.containsKey(source) && sources.size >= 16) return false
        val entry = sources.getOrPut(source) { now to AdmissionGate(60, 256 * 1024) }
        return entry.second.allow(size) && crypto.allow(size)
    }
}

/**
 * Messaging runtime. One instance per process ([get]), not tied to an Activity, so
 * nearby messaging can keep running in the background under [MeshService].
 */
internal class SecureModel(private val application: Application) {
    companion object {
        @Volatile private var instance: SecureModel? = null
        fun get(application: Application): SecureModel =
            instance ?: synchronized(this) { instance ?: SecureModel(application).also { instance = it } }
    }
    var snapshot by mutableStateOf(SecureSnapshot()); private set
    var status by mutableStateOf("Opening protected identity…"); private set
    var locked by mutableStateOf(false); private set
    var busy by mutableStateOf(false); private set
    var meshEnabled by mutableStateOf(false); private set
    /** Nearby messaging is running only for a pairing in progress (the saved setting is still off). */
    var pairingOnly by mutableStateOf(false); private set
    var localPeers by mutableStateOf(0); private set
    /** What carries each nearby link, so screens can say Bluetooth, Wi-Fi Aware or Wi-Fi Direct. */
    var localLinks by mutableStateOf(emptyList<MeshLink>()); private set
    var meshDiscoverable by mutableStateOf(false); private set
    var relayQueued by mutableIntStateOf(0); private set
    /** Messages also travel over the internet (public relays through Tor). Off means no internet calls at all. */
    var internetMessages by mutableStateOf(true); private set
    /** The same setting for the worker threads: false until the identity has opened and read it. */
    @Volatile private var internetOn = false
    /** Wake-ups: "just_yap" or "unified_push" (see [WakeUps]); whether a distributor app is installed. */
    var wakeUpChoice by mutableStateOf(JustYap.id); private set
    var wakeUpsAvailable by mutableStateOf(false); private set
    /** Direct, phone to phone through Tor, when both are online. */
    var directMessages by mutableStateOf(false); private set
    /** How direct is doing, and the friends reached directly (in memory only). */
    var directStatus by mutableStateOf(DirectStatus(DirectPhase.Off)); private set
    var directReach by mutableStateOf<List<DirectReach>>(emptyList()); private set
        private fun publishDirect() {
        if (closed.get()) return
        val status = direct.status
        val reach = direct.presence.snapshot(SystemClock.elapsedRealtime())
        main.post { if (!closed.get()) { if (directStatus != status) directStatus = status; if (directReach != reach) directReach = reach } }
    }
    /** Built-in wake-ups: listen through Tor (true) or directly (false). */
    var wakeViaTor by mutableStateOf(false); private set
    internal val internetOptions get() = InternetOptions(wakeUpChoice, wakeUpsAvailable, directMessages, ::switchWakeUps, ::switchDirect,
        directStatus = directStatus, reachedLastHour = directReach.count { it.minutesAgo != null },
        builtInViaTor = wakeViaTor, setBuiltInViaTor = ::switchWakeViaTor, newBuiltInAddress = ::newWakeAddress)
    /** This phone's own ntfy topic for Built-in wake-ups (empty when it is not in use). Never logged. */
    @Volatile private var wakeTopic = ""
    @Volatile private var wakeTor = false
    @Volatile private var directOn = false
    @Volatile private var wakeUpId = JustYap.id
    @Volatile private var onionGeneration = 0
    /** After a wake-up Yap keeps collecting and hosting until this time (elapsed realtime). */
    @Volatile private var wakeUntil = 0L
    @Volatile private var lastWake = -1L
    /** What friends have told this phone (wake-up and onion addresses), refreshed every few seconds on the worker. */
    @Volatile private var friendCache: Map<String, FriendEndpoint> = emptyMap()
    private var friendCacheAt = -1L
    var draft by mutableStateOf("")
    /** Why the last attachment could not be sent, in plain words; cleared by the next send or by the person. */
    var attachmentNotice by mutableStateOf<String?>(null)
    /** Decoded pictures of ready attachments, by attachment id. */
    val images = mutableStateMapOf<String, ImageBitmap>()
    /** The user's own profile photo (JPEG), kept in the encrypted endpoint database. */
    var profileJpeg by mutableStateOf<ByteArray?>(null); private set
    private val requested = HashSet<String>()
    var scannedQr by mutableStateOf("")
    /** True while we are asking nearby phones for the code we just scanned. */
    var searching by mutableStateOf(false); private set
    @Volatile private var publicState = SecureSnapshot()
    @Volatile private var foreground = false
    /** True while [MeshService] keeps nearby messaging running with no screen open. */
    @Volatile private var background = false
    private val active get() = foreground || background
    /** Open, running in the background, or briefly kept going by a wake-up: what the internet transports need. */
    private val awake get() = active || SystemClock.elapsedRealtime() < wakeUntil || SystemClock.elapsedRealtime() < sendUntil || nostr.busy
    /** A message was just queued: keep pumping for a short while even if Yap is closed, so it is posted. */
    @Volatile private var sendUntil = 0L
    private var lastRequests = -1
    private val lifecycleLock = Any()
    @Volatile private var initialized = false
    private val closed = AtomicBoolean(false)
    private val pumping = AtomicBoolean(false)
    private val main = Handler(Looper.getMainLooper())
    private val worker = ThreadPoolExecutor(1, 1, 0L, TimeUnit.MILLISECONDS, ArrayBlockingQueue(128))
    private val timer = Executors.newSingleThreadScheduledExecutor()
    private val repository = EndpointRepository(File(application.noBackupFilesDir, "messaging"), KeystoreDatabaseKeys(application))
    /** The attempt we started by scanning (the contact id it will become), and when. */
    @Volatile private var scanTarget = ""
    @Volatile private var scanStartedAt = 0L
    /** Engine link numbers for nearby links (pairing frames name a link by number, never by address). */
    private val pairLinks = HashMap<MeshHub.Peer, Int>()
    private val pairPeers = HashMap<Int, MeshHub.Peer>()
    private var nextPairLink = 1
    /** Per-link and phone-wide flood slow mode for nearby envelopes. See FloodGuard. */
    private val floodGuard = FloodGuard({ SystemClock.elapsedRealtime() })
    // Effort stamps of our own envelopes (worker thread only), made once each and handed to native.
    private val ownStamps = LinkedHashMap<String, ByteArray>()
    /** Nearby Flare (debug builds only: its cryptography has had no review). Null means nearby mode stays inactive. */
    private val flare: FlareHost? = if (FlareAvailability.tabShown) FlareHost.create(application) else null
    private val radio = LocalMesh(application,
        report = { say(it) }, changed = { count -> main.post { localPeers = count } },
        visibility = { visible -> main.post { meshDiscoverable = visible } }, record = ::localRecord,
        links = { links -> main.post { localLinks = links } }, flare = flare)
    private val nostr = NostrTransport(
        directory = File(application.noBackupFilesDir, "tor"),
        enabled = { internetOn && !closed.get() },
        foreground = { foreground },
        expected = ::expectedLabels,
        deliver = ::receiveNostr,
        stored = { key -> acknowledged(key, "internet") },
        direct = { bytes, contact -> direct.send(bytes, contact) },
        handedOver = { key -> acknowledged(key, "direct") },
        afterStored = { contact -> direct.wake(contact) },
        hold = PostWakeLock(application))

    /** Direct hand-over through Tor and wake-up pushes (stage 2). */
    private val direct = DirectTransport(
        directory = File(application.noBackupFilesDir, "tor"),
        enabled = { internetOn && directOn && !closed.get() },
        friends = { friendCache },
        generation = { onionGeneration },
        announce = { address, week -> submit(silent = true) { repository.call("onion_set", JSONObject().put("address", address).put("week", week)) } },
        receive = ::receiveDirect,
        changed = ::publishDirect)

    init {
        // Plaintext copies made for opening or sharing a file never outlive the app being closed.
        clearSharedCache()
        // A readable Easy copy left by a backup that was cut short goes first (profile backup, spec 6.2).
        runCatching { BackupFiles(application.filesDir).sweep() }
        submit { openIdentity() }
        timer.scheduleWithFixedDelay({ runCatching { checkPairingNearby() } }, 1, 1, TimeUnit.SECONDS)
        timer.scheduleAtFixedRate({
            if (awake && initialized && !closed.get() && pumping.compareAndSet(false, true)) {
                if (!submit(silent = true) { try { pump() } finally { pumping.set(false) } }) pumping.set(false)
            } else if (!awake && initialized && !closed.get()) direct.stop()
        }, 2, 3, TimeUnit.SECONDS)
    }
    private fun say(message: String) { main.post { if (!closed.get()) status = message.take(240) } }
    private fun submit(silent: Boolean = false, action: () -> Unit): Boolean = try {
        worker.execute {
            if (!closed.get()) try { action() } catch (error: Exception) {
                // The real reason goes to the nearby log (events only: no keys, addresses or content).
                MeshLog.i("endpoint: ${error.javaClass.simpleName}: ${error.message.orEmpty().take(160)}")
                if (repository.locked) {
                    initialized = false; radio.stop()
                    val why = error.message.orEmpty().take(100)
                    main.post { locked = true; status = "Protected identity could not be committed/opened. Retry opening it; no send was published." + if (why.isNotEmpty()) " ($why)" else "" }
                } else if (!silent) say(error.message ?: "Operation could not be completed")
            } catch (_: LinkageError) {
                initialized = false; main.post { locked = true; status = "Native messaging could not load on this device" }
            }
        }; true
    } catch (_: java.util.concurrent.RejectedExecutionException) { if (!silent) say("Messaging is busy; retry shortly"); false }
    private fun publish(result: JSONObject) {
        val view = result.getJSONObject("view")
        val contacts = view.getJSONArray("contacts").let { items -> (0 until items.length()).map { i -> items.getJSONObject(i).let {
            SecureContact(it.getString("id"), it.getString("name"), it.getBoolean("ready"), it.getString("phase"), it.getString("fingerprint"), it.getString("route"), it.optInt("unread"), it.text("through"), it.optBoolean("reconnecting"), it.optBoolean("needs_scan"))
        } } }
        val states = view.optJSONObject("attachments") ?: JSONObject()
        val avatars = HashMap<String, String>()
        val history = view.getJSONArray("messages").let { items -> (0 until items.length()).mapNotNull { i -> items.getJSONObject(i).let {
            val receipt = if (it.isNull("receipt_at")) null else it.getLong("receipt_at")
            val ack = if (it.isNull("acknowledged_at")) null else it.getLong("acknowledged_at")
            val state = it.getString("status")
            val attachment = it.optJSONObject("attachment")?.let { a ->
                val stored = states.optJSONObject(a.getString("id"))
                AttachmentRef(a.getString("id"), a.getInt("kind"), a.getString("name"), a.getString("mime"), a.getLong("size"),
                    stored?.optInt("state") ?: 0, stored?.optLong("received") ?: 0, a.getLong("encrypted_size"),
                    voiceMs = a.optLong("voice_ms"), noSpace = stored?.optBoolean("no_space") == true)
            }
            if (attachment != null && attachment.name == AvatarFileName) {
                // A profile photo is not a chat message: it becomes the contact's picture.
                if (!it.getBoolean("mine") && attachment.ready) avatars[it.getString("contact")] = attachment.id
                null
            } else SecureHistory(it.getString("contact"), ChatMessage(it.getBoolean("mine"), it.getString("body"), state,
                it.getLong("ui_id"), it.getLong("created"), ack,
                failureReason = state.takeIf { s -> s.startsWith("Expired") || s.startsWith("Session retired") }, recipientReceiptAt = receipt, secure = true,
                attachment = attachment,
                hopsLeft = if (it.isNull("hops_left")) null else it.optInt("hops_left"),
                via = parseVia(it.optJSONArray("via")),
                msgId = optText(it, "id"), replyTo = optText(it, "reply_to"), replyQuote = optText(it, "reply_quote"),
                forwarded = it.optBoolean("forwarded"), reactions = parseReactions(it.optJSONArray("reactions")),
                fileName = attachment?.takeIf { a -> a.kind != 1 }?.let { a -> a.name.ifEmpty { it.getString("body") } },
                fileSize = attachment?.takeIf { a -> a.kind != 1 }?.let { a -> "${(a.size + 1023) / 1024} KB" }))
        } } }
        val offer = view.optJSONObject("offer")?.let { PairOffer(it.getString("qr"), it.getLong("expires"), it.getBoolean("reserved")) }
        val shown = offer?.let { "${codeId(it.qr)} reserved=${it.reserved}" } ?: "none"
        if (shown != shownCode) { shownCode = shown; MeshLog.pair("code on screen: $shown") }
        val waiting = view.optJSONObject("groups")?.optJSONArray("waiting")?.let { items -> (0 until items.length()).map { i ->
            items.getJSONObject(i).let { WaitingGroup(it.getString("group"), it.getLong("since")) } } }.orEmpty()
        val joins = view.optJSONObject("groups")?.optJSONArray("joins")?.let { items -> (0 until items.length()).map { i ->
            items.getJSONObject(i).let { GroupJoinView(it.getString("attempt"), it.getBoolean("inviter"), it.getString("state"), it.optString("group").ifEmpty { null }, it.optString("name").ifEmpty { null }) } } }.orEmpty()
        val groups = parseGroups(view.optJSONObject("groups")?.optJSONArray("list"))
        val groupChats = view.optJSONObject("groups")?.optJSONObject("chats")?.let { chats -> chats.keys().asSequence().associateWith { group ->
            val items = chats.getJSONArray(group)
            (0 until items.length()).map { i -> items.getJSONObject(i).let { m ->
                val attachment = m.optJSONObject("attachment")?.let { a ->
                    val stored = states.optJSONObject(a.getString("id"))
                    AttachmentRef(a.getString("id"), a.getInt("kind"), a.getString("name"), a.getString("mime"), a.getLong("size"),
                        stored?.optInt("state") ?: 0, stored?.optLong("received") ?: 0, a.getLong("encrypted_size"),
                        voiceMs = a.optLong("voice_ms"), noSpace = stored?.optBoolean("no_space") == true)
                }
                ChatMessage(m.getBoolean("mine"), m.getString("text"), "", i.toLong() + 1, m.getLong("created"),
                sender = if (m.getBoolean("mine")) null else m.optString("sender_name", "Former member"),
                acknowledgedAt = if (m.isNull("acknowledged_at")) null else m.optLong("acknowledged_at"), group = true,
                hopsLeft = if (m.isNull("hops_left")) null else m.optInt("hops_left"),
                msgId = optText(m, "id"), replyTo = optText(m, "reply_to"), replyQuote = optText(m, "reply_quote"),
                forwarded = m.optBoolean("forwarded"), reactions = parseReactions(m.optJSONArray("reactions")),
                attachment = attachment,
                fileName = attachment?.takeIf { a -> a.kind != 1 }?.let { a -> a.name.ifEmpty { m.getString("text") } },
                fileSize = attachment?.takeIf { a -> a.kind != 1 }?.let { a -> "${(a.size + 1023) / 1024} KB" }) } } } }.orEmpty()
        val groupUnread = view.optJSONObject("groups")?.optJSONObject("unread")?.let { u -> u.keys().asSequence().associateWith { u.optInt(it) } }.orEmpty()
        val next = SecureSnapshot(view.getString("identity"), view.getString("route"), offer, contacts, inSentOrder(history) { it.message.createdAt }, view.getInt("queued"), waiting = waiting, joins = joins, groups = groups,
            groupChats = groupChats.mapValues { (_, list) -> inSentOrder(list) { it.createdAt } }, avatars = avatars,
            hideNames = view.optJSONObject("groups")?.optBoolean("hide_names") == true,
            attachmentLimit = view.optJSONObject("attachment_space")?.optLong("limit") ?: 0,
            attachmentUsed = view.optJSONObject("attachment_space")?.optLong("used") ?: 0,
            attachmentRefused = view.optJSONObject("attachment_space")?.optInt("refused") ?: 0,
            groupUnread = groupUnread,
            friendRequests = parseFriendRequests(view.optJSONObject("groups")?.optJSONArray("friend_requests")))
        for (g in groups) for (r in g.requests) firstSeen.getOrPut(r.proposal) { SystemClock.elapsedRealtime() }
        publishBackup(view, groups)
        publicState = next
        // Pictures that are ready are decoded once, here, off the main thread.
        groups.forEach { g -> if (g.info.photoHave) g.info.photoHash?.let(::loadGroupPhoto) }
        (avatars.values + history.mapNotNull { h -> h.message.attachment?.takeIf { a -> a.kind == 1 && a.ready }?.id } +
            groupChats.values.flatten().mapNotNull { m -> m.attachment?.takeIf { a -> a.kind == 1 && a.ready }?.id }).forEach(::loadImage)
        // A new incoming message while no Yap screen is open: one alert per chat, skipping muted chats.
        // Text and sender are shown only if the person turned that on (see ChatAlerts).
        ChatAlerts.update(application, next, foreground)
        // A join request this phone can act on gets its own generic alert.
        val requests = actionableJoinRequests(groups)
        if (alertDue(lastRequests, requests, foreground, NotificationSettings.joinRequests(application))) JoinRequestAlert.show(application)
        lastRequests = requests
        main.post { if (!closed.get()) { snapshot = next; locked = false } }
    }
    private fun call(operation: String, args: JSONObject = JSONObject()): JSONObject {
        check(initialized || operation == "init" || operation == "view") { "Wait for protected identity to open" }
        val result = try { repository.call(operation, args) } catch (e: Exception) {
            // The exact reason a native call failed, for the group trace.
            if (operation.startsWith("group_") || operation == "receive" || operation == "pending")
                MeshLog.group("call $operation failed: ${e.javaClass.simpleName}: ${e.message.orEmpty().take(160)}")
            throw e
        }
        publish(result)
        val data = result.optJSONObject("data") ?: JSONObject()
        logTrace(data)
        if (operation in OUTGOING_OPERATIONS) messageQueued()
        flareChanged(data, result.optJSONObject("view"))
        return data
    }
    // ---- Friends flares over the internet route (flare engine specification 5.3). The endpoint holds and sends them; this part only
    // tells it the switches, hands it what to post, and turns what it holds into posts for the Flare tab.
    private var flarePolicyLast: Boolean? = null
    private var flareEnhancedLast = false
    @Volatile private var flareHeldView: List<HeldFlare> = emptyList()
    /** Flares the endpoint said are gone or hidden: a retrieval that was already running must not put one back. */
    private val flareGone = HashSet<String>()
    private val flareShownIds = HashSet<String>()
    /** The Flare session that shows received flares, set by the app when the Flare tab exists. */
    @Volatile var flareSession: FlareSession? = null
        set(value) { field = value; value?.let { flare?.attach(it) } }
    /** Hands the session any nearby flare that arrived while it was off. */
    fun flareShowNearby() { flare?.show() }
    fun postNearbyFlare(kind: FlareKind, data: ByteArray, capturedAtElapsed: Long, done: (String?) -> Unit) {
        val host = flare ?: return done(FlareHost.NOT_AVAILABLE)
        host.post(kind, data, capturedAtElapsed) { error -> main.post { done(error) } }
    }
    /** Called on the worker after every native call: the endpoint's lists of gone, hidden and new flares are acted on before anything else. */
    private fun flareChanged(data: JSONObject, view: JSONObject?) {
        val gone = FlareFriendsView.ids(data, "flare_gone")
        synchronized(flareGone) { flareGone.addAll(gone); flareGone.removeAll(FlareFriendsView.ids(data, "flare_shown").toSet()) }
        if (gone.isNotEmpty()) flareSession?.drop(gone.toSet())
        flareHeldView = FlareFriendsView.held(view)
        val session = flareSession ?: return
        if (flareHeldView.none { !it.own }) return
        val have = session.heldPosts().map { it.id }.toSet()
        val fresh = flareHeldView.filter { !it.own && it.id !in have && synchronized(flareGone) { it.id !in flareGone } && flareShownIds.add(it.id) }
        if (fresh.isEmpty()) return
        submit(silent = true) { fresh.forEach { deliverFriendFlare(it, session) } }
    }
    private fun deliverFriendFlare(held: HeldFlare, session: FlareSession) {
        val media = try { repository.call("flare_media", JSONObject().put("id", held.id)).getJSONObject("data") }
            catch (_: Exception) { flareShownIds.remove(held.id); return }
        if (synchronized(flareGone) { held.id in flareGone }) return
        val raw = android.util.Base64.decode(media.getString("bytes"), android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING)
        val file = FlareFiles.newFile(application, if (held.kind == FlareKind.Clip) "mp4" else "webp")
        file.writeBytes(raw)
        val name = publicState.contacts.firstOrNull { it.id == held.contact }?.name.orEmpty()
        val post = FlarePost(held.id, held.kind, FlareSource.Friend, name, held.contact, System.currentTimeMillis(), file)
        // Gone again while it was being written: the file goes with it.
        if (synchronized(flareGone) { held.id in flareGone } || !session.receive(post)) { file.delete(); flareShownIds.remove(held.id) }
    }
    /** The Flare switches may have changed: tells the endpoint what is allowed and what to do about flares it holds. */
    fun flareFriendsPolicy(wanted: Boolean, enhanced: Boolean) {
        flare?.change { it.copy(flareOn = wanted, enhanced = enhanced) }
        if (!initialized) return
        val change = FlareFriendsPolicy.next(flarePolicyLast, wanted, enhanced, flareEnhancedLast) ?: return
        sendFlarePolicy(change) { flareEnhancedLast = enhanced }
    }
    private fun sendFlarePolicy(change: FlarePolicyCall, done: () -> Unit) {
        submit(silent = true) {
            call("flare_policy", change.toJson())
            flarePolicyLast = change.allowed
            if (!change.allowed) flareShownIds.clear()
            done()
        }
    }
    /** "Hide me now" (flare spec 1.9): the host clears nearby Flare and the endpoint cancels and deletes the friends side. */
    fun flareHideMeNow() {
        flare?.hideMeNow()
        // Kept until the endpoint has done it, so that closing Yap first does not leave the flares behind.
        FlarePrefs.setWipePending(application, true)
        wipeFriendsFlares()
    }
    private fun wipeFriendsFlares() {
        if (initialized) sendFlarePolicy(FlareFriendsPolicy.hideMeNow) { FlarePrefs.setWipePending(application, false) }
    }
    /**
     * Posts a photo or clip to every friend ([to] null) or to exactly the contact ids in [to]. [done] gets null when it was queued,
     * or the reason in plain words.
     */
    fun postFriendsFlare(kind: FlareKind, data: ByteArray, to: List<String>?, done: (String?) -> Unit) {
        FlareFriendsRecipients.refusal(to)?.let { reason -> main.post { done(reason) }; return }
        val mime = FlareFriendsLimits.mimeFor(kind, data)
        if (mime == null) { main.post { done("That flare is too big to send to friends. People nearby can still get it.") }; return }
        if (!initialized) { main.post { done("Yap is still opening. Try again in a moment.") }; return }
        val args = JSONObject().put("kind", if (kind == FlareKind.Clip) 3 else 1).put("mime", mime)
            .put("data", android.util.Base64.encodeToString(data, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP))
        FlareFriendsRecipients.put(args, to)
        val ok = submit(silent = true) {
            val error = try { call("flare_post", args); null } catch (e: Exception) { e.message ?: "The flare could not be sent to friends" }
            main.post { done(error) }
        }
        if (!ok) main.post { done("The flare could not be sent to friends") }
    }
    /**
     * Something to send was just queued (worker thread): posts it now instead of at the next 3-second
     * pump, and keeps Yap pumping for 30 seconds so closing the app straight away does not strand it.
     */
    private fun messageQueued() {
        if (!initialized || closed.get()) return
        sendUntil = SystemClock.elapsedRealtime() + SEND_GRACE_MS
        nostr.noteQueued()
        if (pumping.compareAndSet(false, true)) {
            if (!submit(silent = true) { try { pump() } finally { pumping.set(false) } }) pumping.set(false)
        }
    }
    /** Decodes a ready photo attachment once and keeps it for the screens. */
    private fun loadImage(id: String) {
        if (!requested.add(id)) return
        submit(silent = true) {
            val data = repository.call("attachment_get", JSONObject().put("id", id)).getJSONObject("data")
            val raw = android.util.Base64.decode(data.getString("bytes"), android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING)
            val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
            android.graphics.BitmapFactory.decodeByteArray(raw, 0, raw.size, bounds)
            var sample = 1
            while (bounds.outWidth / sample > 2048 || bounds.outHeight / sample > 2048) sample *= 2
            val bitmap = android.graphics.BitmapFactory.decodeByteArray(raw, 0, raw.size, android.graphics.BitmapFactory.Options().apply { inSampleSize = sample })
            if (bitmap != null) main.post { if (!closed.get()) images[id] = bitmap.asImageBitmap() } else requested.remove(id)
        }
    }
    /** Sends a photo (already a JPEG within the small-attachment limit) to a contact, or to a group when [group] is true. */
    fun sendPhoto(target: String, jpeg: ByteArray, group: Boolean = false) =
        sendAttachment(target, group, 1, "photo.jpg", "image/jpeg", jpeg, 0, "Encrypted photo saved to the outgoing queue")
    /** Sends a file the person chose. The caller has already checked it fits [SmallAttachmentMaxBytes]. */
    fun sendFile(target: String, name: String, mime: String, bytes: ByteArray, group: Boolean = false) =
        sendAttachment(target, group, 3, name, mime, bytes, 0, "Encrypted file saved to the outgoing queue")
    /** Sends a recorded voice note of [lengthMs] milliseconds. */
    fun sendVoice(target: String, bytes: ByteArray, lengthMs: Long, group: Boolean = false) =
        sendAttachment(target, group, 2, "voice-note.m4a", "audio/mp4", bytes, lengthMs, "Encrypted voice note saved to the outgoing queue")
    private fun sendAttachment(target: String, group: Boolean, kind: Int, name: String, mime: String, bytes: ByteArray, voiceMs: Long, done: String) {
        main.post { attachmentNotice = null }
        submit {
            val args = JSONObject().put(if (group) "group" else "contact", target).put("kind", kind).put("name", name).put("mime", mime)
                .put("data", android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP))
            if (voiceMs > 0) args.put("voice_ms", voiceMs)
            try { call(if (group) "group_send_attachment" else "send_attachment", args); say(done) }
            catch (error: Exception) {
                if (repository.locked) throw error
                val why = attachmentFailure(error.message.orEmpty())
                main.post { attachmentNotice = why }; say(why)
            }
        }
    }
    /** Changes the attachment storage limit (bytes). Nothing already stored is deleted if it is lowered below what is used. */
    fun setAttachmentLimit(bytes: Long) {
        submit {
            try { repository.call("attachment_limit_set", JSONObject().put("bytes", bytes)); call("view") }
            catch (error: Exception) { if (repository.locked) throw error; say(error.message ?: "The limit could not be changed") }
        }
    }
    /**
     * Writes the decrypted file of a finished attachment into the app's private cache, where the file provider
     * can share it, and reports it on the main thread (null if it could not be made). The copy is plaintext:
     * [clearSharedCache] removes it when the chat is left and at every start.
     */
    fun exportAttachment(id: String, name: String, done: (File?) -> Unit) {
        val accepted = submit(silent = true) {
            val file = try {
                val data = repository.call("attachment_get", JSONObject().put("id", id)).getJSONObject("data")
                val raw = android.util.Base64.decode(data.getString("bytes"), android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING)
                val folder = File(File(application.cacheDir, SharedCacheFolder), id).apply { mkdirs() }
                File(folder, safeFileName(name)).also { it.writeBytes(raw) }
            } catch (_: Exception) { null }
            main.post { if (!closed.get()) done(file) }
        }
        if (!accepted) main.post { done(null) }
    }
    /** Deletes every plaintext copy made by [exportAttachment]. */
    fun clearSharedCache() { File(application.cacheDir, SharedCacheFolder).deleteRecursively() }
    /** Keeps (or removes, with null) the user's profile photo in the encrypted database. */
    fun setProfilePhoto(jpeg: ByteArray?) {
        main.post { profileJpeg = jpeg }
        submit {
            val args = JSONObject()
            if (jpeg != null) args.put("data", android.util.Base64.encodeToString(jpeg, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP))
            repository.call("profile_photo_set", args)
        }
    }
    /** Tells the encrypted database the profile name, so friends are sent it when it changes. */
    fun setProfileName(name: String) { submit { repository.call("profile_name_set", JSONObject().put("name", name.trim())) } }
    private fun openIdentity() {
        val empty = repository.openStore()
        // A restore is only ever into an empty store (spec 7): a waiting copy is no use, and not kept, when an identity already exists.
        if (!empty) pendingRestore.delete()
        if (empty) {
            // No identity yet: if Android handed back a backup, the person is asked before one is made (profile backup, spec 7).
            val offer = findRestoreOffer()
            if (offer != null) { initialized = false; main.post { restoreOffer = offer; status = "Waiting for your answer about restoring"; locked = false }; return }
        }
        val result = repository.initialise(); initialized = true; publish(result)
        finishOpen()
    }
    /** Everything that follows once an identity is open, whether it is new, stored or restored. */
    private fun finishOpen() {
        runCatching { repository.call("profile_name_set", JSONObject().put("name", myProfileName())) }
        val photoData = repository.call("profile_photo_get").getJSONObject("data")
        val photo = if (photoData.isNull("photo")) "" else photoData.getString("photo")
        main.post { profileJpeg = if (photo.isEmpty()) null else android.util.Base64.decode(photo, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING) }
        val settings = repository.settings()
        internetOn = settings.optBoolean("internet", true)
        // Direct through Tor is an emergency fallback, off unless the person turns it on (6 December 2026).
        directOn = settings.optBoolean("direct", false)
        onionGeneration = settings.optInt("onion_gen", 0)
        val choice = WakeUps.of(settings.optString("wakeups").ifEmpty { WakeUps.default(application).id })
        if (!settings.has("wakeups")) repository.saveSettings(settings.put("wakeups", choice.id))
        wakeUpId = choice.id
        // Registering again is harmless and makes the distributor send the address again.
        if (choice.id == UnifiedPushWakeUps.id) choice.start(application)
        if (choice.id == BuiltInWakeUps.id) {
            wakeTor = settings.optBoolean("wake_tor")
            var topic = settings.optString("wake_topic")
            if (!WakeTopic.isValid(topic)) { topic = WakeTopic.generate(); repository.saveSettings(settings.put("wake_topic", topic)) }
            wakeTopic = topic
            // Telling the endpoint the same address again is harmless.
            runCatching { repository.call("push_endpoint_set", JSONObject().put("url", WakeTopic.pushUrl(WakeTopic.DEFAULT_SERVER, topic))) }
        }
        main.post { wakeViaTor = wakeTor }
        val unifiedPushHere = UnifiedPushWakeUps.available(application)
        main.post { wakeUpChoice = choice.id; wakeUpsAvailable = unifiedPushHere; directMessages = directOn }
        syncWakeUps()
        // The stored Flare switches and hidden posters go in before the first link or message is handled (flare spec 5.2).
        val wanted = FlarePrefs.wanted(application); val enhanced = FlareEnhancedSecurity.load(application)
        flare?.start(FlareSwitches(wanted, enhanced, settings.optBoolean("mesh"), internetOn))
        if (FlareAvailability.tabShown && FlarePrefs.wipePending(application)) wipeFriendsFlares()
        if (FlareAvailability.tabShown) flareFriendsPolicy(wanted, enhanced)
        main.post { internetMessages = internetOn; meshEnabled = settings.optBoolean("mesh"); locked = false }
        say("Identity ready · experimental debug build")
        if (settings.optBoolean("mesh") && foreground) MeshService.start(application)
        if (active) resumeConfigured()
        // Tor starts as soon as Yap is running, so the first send never waits for it.
        nostr.keepReady()
    }
    fun reopen() { submit { openIdentity() } }

    // ---- Profile backup (stage 4 of docs/proposals/profile-backup-spec-v1.md). Engine calls run on the one worker, like all others.
    /** Not null while the first-run question "Restore this Yap?" is open: nothing has been made on this phone yet. */
    var restoreOffer by mutableStateOf<RestoreOffer?>(null); private set
    var restoreWorking by mutableStateOf(false); private set
    var restoreError by mutableStateOf(""); private set
    /** The profile and chat settings of a restore that just finished; the screens take them once and set this back to null. */
    var restoredProfile by mutableStateOf<RestoredProfile?>(null)
    /** What the engine says about restored friends, groups being rejoined and a move to another phone. */
    var backupView by mutableStateOf(BackupView()); private set
    @Volatile private var lastBackupView = BackupView()
    @Volatile private var moved = false
    /** A group return just finished: the screens ask once for a fresh backup. A prompt only; nothing is written by it. */
    var backupFreshPrompt by mutableStateOf(BackupPrefs(application).freshBackupPrompt); private set
    private val backupPrefs by lazy { BackupPrefs(application) }
    private val backupFiles by lazy { BackupFiles(application.filesDir) }
    private val pendingRestore by lazy { PendingRestore(application) }
    private fun unb64(text: String) = android.util.Base64.decode(text, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING)

    private fun publishBackup(view: JSONObject, groups: List<SecureGroup>) {
        val next = BackupView.parse(view.optJSONObject("backup"))
        val finished = finishedReturns(lastBackupView.returning, next.returning, groups.filter { it.member }.map { it.id }.toSet())
        lastBackupView = next
        if (next.moved && !moved) { moved = true; radio.stop() }
        if (finished.isNotEmpty()) backupPrefs.freshBackupPrompt = true
        main.post { backupView = next; if (finished.isNotEmpty()) backupFreshPrompt = true }
    }
    fun dismissFreshBackupPrompt() { backupPrefs.freshBackupPrompt = false; main.post { backupFreshPrompt = false } }

    private fun findRestoreOffer(): RestoreOffer? {
        val body = pendingRestore.load()
        val easy = body?.let { runCatching { previewOf(repository.stateless("backup_inspect", JSONObject().put("body", b64(it)))) }.getOrNull() }
        // A pending restore the engine cannot read is not kept.
        if (body != null && easy == null) pendingRestore.delete()
        val strict = backupFiles.strictExists()
        return if (easy != null || strict) RestoreOffer(easy, strict) else null
    }
    private fun previewOf(result: JSONObject): BackupPreview = result.getJSONObject("data").let {
        BackupPreview(it.getInt("friends"), it.getInt("groups"), it.getLong("created"), it.getLong("counter")) }

    /** The recovery code's typing check (spec 5.2). Calls [done] on the main thread with a plain sentence, or null when the code looks right. */
    fun backupCheckCode(code: String, done: (String?) -> Unit) { submit(silent = true) {
        val reason = try {
            val data = repository.stateless("backup_code_check", JSONObject().put("code", code)).getJSONObject("data")
            if (data.optBoolean("valid")) null else when (data.optString("reason")) {
                "length" -> "A recovery code has 64 characters in 16 groups of four."
                "symbol" -> "That code has a character Yap does not use."
                else -> "A character in that code was typed wrongly. Check it against your copy."
            }
        } catch (_: Exception) { "That code could not be checked." }
        main.post { done(reason) }
    } }
    /** A new recovery code, shown once. Nothing is stored. */
    fun backupNewCode(done: (String?) -> Unit) { submit {
        val code = runCatching { repository.stateless("backup_code_new", JSONObject()).getJSONObject("data").getString("code") }.getOrNull()
        main.post { done(code) }
    } }
    /** Opens the Strict file with [code] without applying anything, for "Restore this Yap?". The answer is one sentence either way. */
    fun inspectStrict(code: String, done: (BackupPreview?, String) -> Unit) { submit {
        val file = backupFiles.strictBytes()
        val outcome = try {
            if (file == null) throw IllegalStateException(BackupWrongCode)
            previewOf(repository.stateless("backup_inspect", JSONObject().put("container", b64(file)).put("code", code))) to ""
        } catch (_: Exception) { null to BackupWrongCode }
        main.post { done(outcome.first, outcome.second) }
    } }
    fun restoreEasy() = submit { val body = pendingRestore.load(); if (body == null) main.post { restoreError = "That backup is no longer here." } else doRestore(JSONObject().put("body", b64(body))) }
    fun restoreStrict(code: String) = submit {
        val file = backupFiles.strictBytes()
        if (file == null) main.post { restoreError = BackupWrongCode } else doRestore(JSONObject().put("container", b64(file)).put("code", code))
    }
    /** "Start fresh": nothing is restored, the waiting backups are deleted, and a new identity is made. */
    fun declineRestore() = submit {
        pendingRestore.delete(); backupFiles.deleteBoth(); backupPrefs.mode = BackupMode.Off
        val result = repository.initialise(); initialized = true; publish(result)
        main.post { restoreOffer = null }
        finishOpen()
    }
    private fun doRestore(args: JSONObject) {
        main.post { restoreWorking = true; restoreError = "" }
        try {
            val result = repository.restore(args)
            initialized = true
            val data = result.getJSONObject("data")
            val name = data.optString("name")
            application.getSharedPreferences("yap_profile", android.content.Context.MODE_PRIVATE).edit().putString("name", name).apply()
            // What was restored leaves the phone: the pending copy or the sealed file, best effort (spec 7, step 7). The setting is Off.
            pendingRestore.delete(); backupFiles.deleteBoth()
            backupPrefs.mode = BackupMode.Off; backupPrefs.restoredNote = true
            publish(result)
            main.post { restoredProfile = RestoredProfile(name, data.optJSONObject("settings")); restoreOffer = null; restoreWorking = false }
            finishOpen()
        } catch (error: Exception) {
            MeshLog.i("restore: ${error.javaClass.simpleName}")
            val words = when {
                error.message.orEmpty().startsWith("That code") -> BackupWrongCode
                error.message.orEmpty().startsWith("Check your clock") -> error.message.orEmpty()
                else -> "That backup could not be restored. Nothing was changed on this phone."
            }
            main.post { restoreWorking = false; restoreError = words }
        }
    }

    private fun backupArguments(sealed: Boolean): JSONObject {
        val args = JSONObject().put("name", myProfileName()).put("sealed", sealed)
            .put("settings", BackupSettingsCodec.export(ChatPrefs.on(application)))
        profileJpeg?.takeIf { it.size <= 262_144 }?.let { args.put("photo", b64(it)) }
        return args
    }
    /** Writes the sealed file under the stored root and reads it back before saying so (worker thread). Returns null when it worked, or the reason. */
    private fun writeSealedFile(): String? = try {
        val made = call("backup_export", backupArguments(sealed = true))
        val container = unb64(made.getString("container"))
        backupFiles.writeStrict(container)
        val check = call("backup_verify", JSONObject().put("container", b64(backupFiles.strict.readBytes()))
            .put("backup_id", made.getString("backup_id")).put("counter", made.getLong("counter")))
        if (check.optBoolean("matches")) { backupPrefs.lastWritten = System.currentTimeMillis(); backupPrefs.lastProblem = ""; null }
        else "The saved file did not read back as expected."
    } catch (error: Exception) { error.message?.take(120) ?: "The file could not be saved." }
    private fun backupMaintain() {
        if (backupPrefs.mode == BackupMode.Strict && System.currentTimeMillis() - backupPrefs.lastWritten > BackupDayMs) {
            backupPrefs.lastProblem = writeSealedFile().orEmpty()
        }
    }
    /** Easy: the engine keeps no key, and the readable copy is made only while Android runs a backup. Strict's file goes. */
    fun backupTurnOnEasy(done: (String?) -> Unit) { submit {
        val problem = try {
            if (!BackupAdmission.easyOffered(Build.VERSION.SDK_INT)) "Easy needs Android 12 or later." else {
                call("backup_key_clear"); backupFiles.deleteStrict()
                backupPrefs.mode = BackupMode.Easy; backupPrefs.lastWritten = 0; backupPrefs.lastHandedToAndroid = 0; backupPrefs.lastProblem = ""
                android.app.backup.BackupManager(application).dataChanged()
                null
            }
        } catch (error: Exception) { error.message?.take(120) ?: "Easy could not be turned on." }
        main.post { done(problem) }
    } }
    /** Strict: the code was shown and checked; the engine keeps only the key made from it (the Keystore-protected root, spec 5.3.1). */
    fun backupTurnOnStrict(code: String, done: (String?) -> Unit) { submit {
        val problem = try {
            call("backup_key_set", JSONObject().put("code", code))
            backupFiles.deleteEasy()
            val failure = writeSealedFile()
            if (failure != null) { call("backup_key_clear"); backupFiles.deleteStrict(); failure }
            else { backupPrefs.mode = BackupMode.Strict; android.app.backup.BackupManager(application).dataChanged(); null }
        } catch (error: Exception) { runCatching { call("backup_key_clear") }; error.message?.take(120) ?: "Strict could not be turned on." }
        main.post { done(problem) }
    } }
    /** Off: both files and the key are deleted from this phone. Copies Android or Google may hold are not Yap's to delete. */
    fun backupTurnOff(done: (String?) -> Unit) { submit {
        val problem = try { call("backup_key_clear"); backupFiles.deleteBoth(); backupPrefs.mode = BackupMode.Off; null }
            catch (error: Exception) { error.message?.take(120) ?: "Backup could not be turned off." }
        main.post { done(problem) }
    } }
    /** "Back up now": Strict rewrites and reads back the sealed file; Easy asks Android to run a backup (Android decides when). */
    fun backupNow(done: (String?) -> Unit) { submit {
        val problem = when (backupPrefs.mode) {
            BackupMode.Strict -> writeSealedFile().also { backupPrefs.lastProblem = it.orEmpty(); android.app.backup.BackupManager(application).dataChanged() }
            BackupMode.Easy -> { android.app.backup.BackupManager(application).dataChanged(); null }
            BackupMode.Off -> null
        }
        main.post { done(problem) }
    } }
    /** For the backup agent (binder thread): the padded Easy body, or null when the identity is not open, is moved, or took too long. */
    fun exportEasyBlocking(): ByteArray? {
        var out: ByteArray? = null
        val latch = java.util.concurrent.CountDownLatch(1)
        val queued = submit(silent = true) {
            try { out = unb64(call("backup_export", backupArguments(sealed = false)).getString("body")) } catch (_: Exception) {} finally { latch.countDown() }
        }
        return if (queued && latch.await(25, TimeUnit.SECONDS)) out else null
    }
    /** For the backup agent: bring the sealed file up to date just before Android runs a backup. */
    fun refreshSealedBlocking(): String? {
        var problem: String? = "Yap was not ready."
        val latch = java.util.concurrent.CountDownLatch(1)
        val queued = submit(silent = true) { try { problem = writeSealedFile() } catch (_: Exception) {} finally { latch.countDown() } }
        return if (queued && latch.await(25, TimeUnit.SECONDS)) problem else "Yap was not ready."
    }
    fun setForeground(value: Boolean) {
        synchronized(lifecycleLock) {
            foreground = value
            // Nearby messaging that is on only for a pairing never keeps running unseen.
            if (!value) endPairingNearby()
            if (value) { MeshService.clearNewMessage(application); JoinRequestAlert.clear(application) }
            // With nearby messaging on, MeshService keeps everything running.
            if (!value && !background) { stopTransports(); return }
        }
        submit(silent = true) { if (initialized) { val here = UnifiedPushWakeUps.available(application); main.post { wakeUpsAvailable = here }; resumeConfigured()
            if (foreground && internetOn) { nostr.keepReady(); nostr.warmRecent() }
            if (foreground && internetOn && directOn) { refreshFriends(); direct.warmUp() } } }
        // A screen is visible, so Android allows the small wake-up service to start.
        if (value) syncWakeUps()
    }
    /** Called by [MeshService] when it starts and stops. */
    fun setBackground(value: Boolean) {
        synchronized(lifecycleLock) {
            background = value
            if (!value && !foreground) { stopTransports(); syncWakeUps(); return }
        }
        syncWakeUps()
        if (value) submit(silent = true) { if (initialized) { resumeConfigured(); nostr.keepReady() } }
    }
    private fun stopTransports() { radio.stop(); main.post { localPeers = 0; localLinks = emptyList() } }
    private fun resumeConfigured() = synchronized(lifecycleLock) {
        if (!active) return@synchronized
        if (repository.settings().optBoolean("mesh")) radio.start(bluetoothAllowed = permissions(), proximityWifiAllowed = proximityWifiPermission())
    }
    private fun permissions(): Boolean {
        val required = if (Build.VERSION.SDK_INT >= 31) listOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT, Manifest.permission.BLUETOOTH_ADVERTISE)
            else listOf(Manifest.permission.ACCESS_FINE_LOCATION)
        return required.all { application.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }
    }
    private fun proximityWifiPermission(): Boolean {
        val permission = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.NEARBY_WIFI_DEVICES else Manifest.permission.ACCESS_FINE_LOCATION
        return application.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }
    fun enableMesh() {
        // On for a pairing already: it becomes the normal saved "on", and the running radio is left alone.
        val runningForPairing = pairingNearby.userTurnedOn()
        submit {
        val settings = repository.settings().put("mesh", true); repository.saveSettings(settings)
        flare?.change { it.copy(nearbyOn = true) }
        main.post { meshEnabled = true; pairingOnly = false }; synchronized(lifecycleLock) { if (active && !runningForPairing) { radio.stop(); radio.start(bluetoothAllowed = permissions(), proximityWifiAllowed = proximityWifiPermission()) } }
        if (foreground) MeshService.start(application)
    } }
    fun disableMesh() {
        pairingNearby.end(); main.post { pairingOnly = false }
        flare?.change { it.copy(nearbyOn = false) }
        radio.stop(); MeshService.stop(application)
        submit { repository.saveSettings(repository.settings().put("mesh", false)); main.post { meshEnabled = false } }
    }
    // Nearby messaging for a pairing only: the saved "mesh" setting stays off, MeshService is not started
    // (a pairing screen is open), and the radio is switched off again by [checkPairingNearby].
    private val pairingNearby = PairingNearby()
    @Volatile private var pairingScreens = 0
    @Volatile private var seenGroupJoin = false
    /** A pairing screen opened or closed (called on the main thread). */
    fun pairingScreen(open: Boolean) { pairingScreens = (pairingScreens + if (open) 1 else -1).coerceAtLeast(0) }
    /**
     * A scan or tap is about to start a pairing while nearby messaging is off: run the radio for it without saving
     * the setting. Returns false when it cannot (no Bluetooth permission yet), and the caller turns nearby messaging
     * on the usual way, which asks for the permission.
     */
    fun startPairingNearby(): Boolean {
        if (meshEnabled || !permissions()) return false
        synchronized(lifecycleLock) {
            if (!foreground || closed.get()) return false
            scanTarget = ""; scanStartedAt = 0L; seenGroupJoin = false
            if (pairingNearby.begin(SystemClock.elapsedRealtime(), savedOn = false)) {
                radio.start(bluetoothAllowed = true, proximityWifiAllowed = proximityWifiPermission())
            }
        }
        main.post { pairingOnly = true }
        return true
    }
    private fun endPairingNearby() {
        if (!pairingNearby.end()) return
        radio.stop()
        main.post { localPeers = 0; localLinks = emptyList(); pairingOnly = false }
    }
    private fun checkPairingNearby() {
        if (!pairingNearby.active) return
        val now = SystemClock.elapsedRealtime()
        val state = publicState; val target = scanTarget
        var inProgress = false
        if (target.isNotEmpty()) {
            val contact = state.contacts.firstOrNull { it.id == target }
            val join = state.joins.firstOrNull { it.attempt == target }
            if (join != null) seenGroupJoin = true
            when {
                contact?.ready == true || join?.state == "request_sent" -> pairingNearby.finished(now)
                contact?.phase?.startsWith("Pairing expired") == true -> pairingNearby.failed(now)
                // A join attempt that was there and has gone: finished, or refused.
                join == null && contact == null && seenGroupJoin -> pairingNearby.finished(now)
                else -> inProgress = searching || contact != null || join != null
            }
        } else inProgress = searching
        if (pairingNearby.shouldStop(now, pairingScreens > 0, inProgress)) endPairingNearby()
    }
    // Offers are no longer broadcast to every nearby phone: a bundle contains the
    // permanent identity key. It is only sent to a phone that proves it scanned our QR.
    fun makeOffer() { submit { pairCall("offer", JSONObject()); say("Fresh pairing code created. Both people must scan and confirm.") } }
    /** Swap the on-screen code for a fresh one. Never replaces a code a friend has already scanned. */
    fun rotateOffer() { submit(silent = true) {
        val offer = publicState.offer
        if (initialized && offer?.reserved != true) pairCall("offer", JSONObject())
    } }
    /** The person asked for a new code after a pairing went wrong: drop even a code a friend has found. */
    fun newCode() { submit { pairCall("offer", JSONObject().put("force", true)); say("New code ready. Scan each other again.") } }
    fun ensureOffer() { submit { if (initialized && publicState.offer == null) pairCall("offer", JSONObject()) } }
    /** Marks the code on screen as an invitation to `group` (hex-free: the engine's own id text). Both people still scan each other's codes. */
    /** The invitation is over: the code on screen goes back to being an ordinary friend code. */
    fun endGroupInvite() { inviteGroup = null; submit(silent = true) { call("group_uninvite") } }
    fun inviteToGroup(group: String) { submit { MeshLog.group("host: marking the code on screen as a group invitation"); call("group_invite", JSONObject().put("group", group)) } }
    /** The joiner has seen the invitation and chooses to ask. Sends the request over the open link. */
    fun sendJoinRequest(attempt: String) { submit { MeshLog.group("ui: ask to join pressed"); sendPairFrames(call("group_join_send", JSONObject().put("attempt", attempt))) } }
    fun importPairing(text: String, name: String, joinGroup: Boolean = false) {
        if (text.length > 256) { say("Not a Yap pairing code"); return }
        submit {
            val data = pairCall("scan", JSONObject().put("qr", text.trim()).put("name", name).put("join_group", joinGroup)
                .apply { if (joinGroup && publicState.hideNames && joinGroupName.isNotBlank()) put("group_name", joinGroupName.trim()) })
            scanTarget = data.getString("attempt"); scanStartedAt = SystemClock.elapsedRealtime()
            MeshLog.pair("scanned a code ${codeId(text.trim())}, looking for that phone")
            // A friend's find that came in before this scan is answered at once.
            sendPairFrames(data)
            main.post { searching = true }
            say("Looking for that phone nearby. Keep both phones close with nearby messaging on.")
            pairTick()
        }
    }
    private fun myProfileName(): String =
        application.getSharedPreferences("yap_profile", android.content.Context.MODE_PRIVATE).getString("name", "").orEmpty().trim()
    private fun pairLinkId(peer: MeshHub.Peer): Int = synchronized(pairLinks) {
        pairLinks.getOrPut(peer) {
            val id = nextPairLink++; pairPeers[id] = peer
            MeshLog.pair("link $id bound for pairing")
            id
        }
    }
    /** The engine's own pairing trace lines, written to the log as they come back from a call. */
    private fun logTrace(data: JSONObject) {
        val lines = data.optJSONArray("trace") ?: return
        for (i in 0 until lines.length()) {
            val line = lines.getString(i)
            if (line.startsWith("group: ")) MeshLog.group("engine: " + line.removePrefix("group: ")) else MeshLog.pair("engine: " + line)
        }
    }
    /** A pairing call: its trace lines, and its refusal text if it throws. */
    private fun pairCall(operation: String, args: JSONObject): JSONObject {
        val data = try { call(operation, args) } catch (e: Exception) {
            MeshLog.pair("call $operation refused or failed: ${e.javaClass.simpleName}: ${e.message.orEmpty().take(160)}")
            throw e
        }
        return data
    }
    /** Four bytes of the code's commitment, as hex: which code a QR text is, without the code. */
    private fun codeId(qr: String): String = runCatching {
        val raw = android.util.Base64.decode(qr.removePrefix("yap:v2:"), android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)
        raw.copyOfRange(53, 57).joinToString("") { "%02x".format(it) }
    }.getOrDefault("?")
    private var shownCode = ""
    /** Sends the frames the engine produced; each names its link by number. */
    private fun sendPairFrames(data: JSONObject) {
        val frames = data.optJSONArray("frames") ?: return
        for (i in 0 until frames.length()) {
            val f = frames.getJSONObject(i)
            val peer = synchronized(pairLinks) { pairPeers[f.getInt("link")] }
            if (peer == null) { MeshLog.pair("frame for link ${f.getInt("link")} not sent: link unknown"); continue }
            if (peer.isClosed) MeshLog.pair("frame for link ${f.getInt("link")} not sent: link closed")
            if (!peer.isClosed) {
                peer.send(f.getInt("kind"), decodeToken(f.getString("bytes")))
                MeshLog.pair("sent " + when (f.getInt("kind")) { MeshFrames.PAIR_FIND -> "find"; MeshFrames.PAIR_HANDSHAKE -> "handshake"; else -> "data" } + " on link ${f.getInt("link")}")
            }
        }
    }
    /** Tells the engine about links that went away and sends the `PAIR_FIND`s that are due. */
    private fun pairTick() {
        val gone = synchronized(pairLinks) {
            val dead = pairLinks.filter { it.key.isClosed }
            dead.forEach { pairLinks.remove(it.key); pairPeers.remove(it.value) }
            dead.values.toList()
        }
        gone.forEach { MeshLog.pair("link $it closed, unbound"); pairCall("link_lost", JSONObject().put("link", it)) }
        // A friend being added through a group finishes over group pieces, not a nearby pairing link.
        val pairing = publicState.offer?.reserved == true || publicState.contacts.any { !it.ready && !it.phase.startsWith("Pairing expired") && it.through == null }
        if (!pairing) return
        val links = radio.connections().map { pairLinkId(it) }
        // Two different messages after 30 seconds: no phone in range, or a phone that does not answer.
        if (scanStartedAt != 0L && SystemClock.elapsedRealtime() - scanStartedAt > 30_000) {
            if (publicState.contacts.any { it.id == scanTarget } || publicState.joins.any { it.attempt == scanTarget }) { scanStartedAt = 0L; main.post { searching = false } }
            else {
                scanStartedAt = 0L; main.post { searching = false }
                pairingNearby.failed(SystemClock.elapsedRealtime())
                MeshLog.pair("30 s passed with no contact: ${if (links.isEmpty()) "no nearby link" else "${links.size} link(s) but no finished pairing"}")
                say(if (links.isEmpty()) "Other phone not found. Turn on nearby messaging on both phones and keep them close."
                    else "Couldn't connect. Check you both scanned the right code.")
            }
        }
        if (links.isEmpty()) return
        sendPairFrames(pairCall("pair_tick", JSONObject().put("links", org.json.JSONArray(links)).put("my_name", myProfileName())))
    }
    /** Sends a text to a group this phone belongs to. Same limits as a one-to-one text. */
    fun sendGroup(group: String) {
        if (busy) return
        val body = draft; busy = true
        val reply = replyTo
        if (!submit {
            try {
                MeshLog.group("ui: send group text (${body.length} chars)")
                if (reply == null) call("group_send", JSONObject().put("group", group).put("text", body))
                else call("group_send_extras", JSONObject().put("group", group).put("text", body).put("reply_to", reply.msgId).put("quote", reply.quote))
                main.post { if (draft == body) draft = ""; replyTo = null }; say("Group message saved to the outgoing queue") }
            finally { main.post { busy = false } }
        }) busy = false
    }
    /**
     * Sends a reply typed into a notification: only [text], to one chat, through the same native calls as the chat screen.
     * It leaves the chat's unsent draft alone. [done] says whether it was saved to the outgoing queue; if the identity
     * could not be opened, nothing is sent and it says false.
     */
    fun sendReply(id: String, group: Boolean, text: String, done: (Boolean) -> Unit) {
        if (!submit(silent = true) {
            val sent = initialized && try {
                call(if (group) "group_send" else "send", JSONObject().put(if (group) "group" else "contact", id).put("text", text)); true
            } catch (_: Exception) { false }
            done(sent)
        }) done(false)
    }
    fun send(contact: String) {
        if (busy) return
        val body = draft; busy = true
        val reply = replyTo
        if (!submit {
            try {
                if (reply == null) call("send", JSONObject().put("contact", contact).put("text", body))
                else call("send_extras", JSONObject().put("contact", contact).put("text", body).put("reply_to", reply.msgId).put("quote", reply.quote))
                main.post { if (draft == body) draft = ""; replyTo = null }; say("Encrypted message saved to the outgoing queue") }
            finally { main.post { busy = false } }
        }) busy = false
    }
    /** The message the next text answers (null: an ordinary message). Cleared when the text is sent or the chat is left. */
    var replyTo by mutableStateOf<ReplyTarget?>(null)
    /** Reacts to a message with [emoji] (empty takes this phone's reaction away). [chat] is "secure:id" or "group:id". */
    fun react(chat: String, msgId: String, emoji: String) { submit {
        if (chat.startsWith("group:")) call("group_react", JSONObject().put("group", chat.removePrefix("group:")).put("target", msgId).put("emoji", emoji))
        else call("react", JSONObject().put("contact", chat.removePrefix("secure:")).put("target", msgId).put("emoji", emoji))
    } }
    /**
     * Sends each of [items] to each chat in [targets] ("secure:id" or "group:id"). Text goes as "Forwarded" text.
     * A photo, file or voice note is sent again as a new attachment under a new file key, with no label (the attachment format has no field for one).
     */
    fun forward(items: List<ChatMessage>, targets: List<String>) { submit {
        var failed = 0
        for (target in targets) {
            val group = target.startsWith("group:")
            val id = target.substringAfter(':')
            for (m in items) try {
                val a = m.attachment
                if (a == null) {
                    call(if (group) "group_send_extras" else "send_extras", JSONObject().put(if (group) "group" else "contact", id).put("text", m.body).put("forwarded", true))
                } else {
                    val data = repository.call("attachment_get", JSONObject().put("id", a.id)).getJSONObject("data")
                    val args = JSONObject().put(if (group) "group" else "contact", id).put("kind", a.kind).put("name", a.name).put("mime", a.mime).put("data", data.getString("bytes"))
                    if (a.voiceMs > 0) args.put("voice_ms", a.voiceMs)
                    call(if (group) "group_send_attachment" else "send_attachment", args)
                }
            } catch (e: Exception) { if (repository.locked) throw e; failed++ }
        }
        say(if (failed == 0) "Forwarded" else "Some messages couldn't be forwarded")
    } }
    fun retry() { submit { if (active) pump(force = true); else say("Open Yap to retry saved messages") } }
    fun retire(contact: String) { submit { call("retire", JSONObject().put("contact", contact)); say("Old session retired. Existing relay copies cannot be recalled.") } }
    fun clearHistory() { submit { call("clear_history"); say("Visible encrypted history cleared. Queued ciphertext and replay protection remain.") } }
    /** The group being invited to from the code screen (null: an ordinary friend code), and whether the scan joins a group. */
    var inviteGroup by mutableStateOf<String?>(null)
    var joinGroupScan by mutableStateOf(false)
    /** The group this person just made, so the screen can go on to its invitation. */
    var createdGroup by mutableStateOf<String?>(null)
    /** When this phone first saw each open join request (the host's reading of its age). */
    private val firstSeen = HashMap<String, Long>()
    /** Makes a group (an ordinary one; a collective is a later switch on a group that exists). */
    /** Pictures of groups, decoded once, by the picture's hash. */
    val groupImages = mutableStateMapOf<String, ImageBitmap>()
    private val groupPhotoRequested = HashSet<String>()
    private fun b64(bytes: ByteArray) = android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)
    /** A name is required; the description and picture are optional (owner decision, 1 December 2026). */
    /** The name chosen for the next group this phone joins by scanning (used only while real names are hidden). */
    var joinGroupName by mutableStateOf("")
    /** "Hide my real name in groups": each group then gets its own name for this person. */
    fun setHideNames(on: Boolean) { submit { call("group_names_mode", JSONObject().put("hide", on)); groupTick() } }
    /** Changes the name this person uses in one group; the group is told with a new name event. */
    fun setGroupName(group: String, name: String) { submit {
        call("group_name_set", JSONObject().put("group", group).put("name", name)); groupTick(); say("Your name in this group is saved")
    } }
    fun createGroup(scramble: Boolean, name: String, description: String, photo: ByteArray?, myName: String = "") { MeshLog.group("ui: create group requested (scramble $scramble)"); submit {
        val args = JSONObject().put("minutes", 5).put("group_scramble", scramble).put("name", name).put("description", description)
        if (publicState.hideNames && myName.isNotBlank()) args.put("my_name", myName.trim())
        if (photo != null) { val put = call("group_photo_put", JSONObject().put("bytes", b64(photo))); args.put("photo_hash", put.getString("hash")).put("photo_size", put.getLong("size")) }
        val made = call("group_create", args)
        main.post { createdGroup = made.getString("group") }
    } }
    /** Saves a new name, description and picture. [photo] null keeps the picture the group has; [removePhoto] clears it. */
    fun setGroupInfo(group: String, name: String, description: String, photo: ByteArray?, removePhoto: Boolean) { submit {
        val args = JSONObject().put("group", group).put("name", name).put("description", description)
        if (photo != null) { val put = call("group_photo_put", JSONObject().put("bytes", b64(photo))); args.put("photo_hash", put.getString("hash")).put("photo_size", put.getLong("size")) }
        else if (!removePhoto) publicState.groups.firstOrNull { it.id == group }?.info?.photoHash?.let { args.put("photo_hash", it).put("photo_size", publicState.groups.first { g -> g.id == group }.info.photoSize) }
        val done = call("group_info_set", args)
        if (!done.optBoolean("valid", true)) say("Only an admin can change this group's name, description or picture") else say("Group info saved")
        groupTick()
    } }
    /** Decodes a group picture this phone holds, once, for the screens. */
    private fun loadGroupPhoto(hash: String) {
        if (!groupPhotoRequested.add(hash)) return
        submit(silent = true) {
            val text = repository.call("group_photo_get", JSONObject().put("hash", hash)).getJSONObject("data").text("bytes")
            val raw = text?.let { android.util.Base64.decode(it, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING) }
            val bitmap = raw?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size) }
            if (bitmap != null) main.post { if (!closed.get()) groupImages[hash] = bitmap.asImageBitmap() } else groupPhotoRequested.remove(hash)
        }
    }
    /** The engine's own work for groups: welcome, hand-overs, removals, retries. Cheap when idle. */
    private fun groupTick() { runCatching { call("group_tick") } }
    fun proposeRemoval(group: String, target: String) { MeshLog.group("ui: propose a removal"); submit {
        call("group_propose_revoke", JSONObject().put("group", group).put("target", target)); groupTick() } }
    fun voteRemoval(group: String, proposal: String) { MeshLog.group("ui: vote to remove"); submit {
        call("group_vote_revoke", JSONObject().put("group", group).put("proposal", proposal)); groupTick() } }
    /** Changes toolkit settings; only what is passed changes. The engine and the group's rules decide who may. */
    fun changeSettings(group: String, change: JSONObject) { MeshLog.group("ui: change group settings"); submit {
        val done = call("group_change_settings", change.put("group", group))
        say(if (done.optBoolean("valid", false)) "Group settings saved" else "Only the SuperAdmin can change these settings")
        groupTick() } }
    /** A collective's members propose new settings; the others vote. */
    fun proposeSettings(group: String, change: JSONObject) { MeshLog.group("ui: propose group settings"); submit {
        call("group_propose_settings", change.put("group", group)); say("Vote started"); groupTick() } }
    fun voteSettings(group: String, proposal: String) { MeshLog.group("ui: vote on group settings"); submit {
        call("group_vote_settings", JSONObject().put("group", group).put("proposal", proposal)); groupTick() } }
    fun setAdmin(group: String, target: String, admin: Boolean) { MeshLog.group("ui: set admin $admin"); submit {
        val done = call("group_set_admin", JSONObject().put("group", group).put("target", target).put("admin", admin))
        say(if (done.optBoolean("valid", false)) (if (admin) "Made an admin" else "Admin removed") else "The group's rules do not allow that")
        groupTick() } }
    /** Approves a join request. The age is this phone's own reading: time since it first saw the request. */
    fun approveJoin(group: String, proposal: String) { MeshLog.group("ui: approve a join request"); submit {
        call("group_approve", JSONObject().put("group", group).put("proposal", proposal).put("age_ms", ageOf(proposal))); groupTick() } }
    fun admitJoin(group: String, proposal: String) { MeshLog.group("ui: let in a join request (age ${ageOf(proposal)} ms)"); submit {
        call("group_admit", JSONObject().put("group", group).put("proposal", proposal).put("age_ms", ageOf(proposal))); groupTick() } }
    private fun ageOf(proposal: String): Long = SystemClock.elapsedRealtime() - (firstSeen[proposal] ?: SystemClock.elapsedRealtime())
    /** Leaves a group: one signed event, no vote. The others change the group keys. */
    fun leaveGroup(group: String) { MeshLog.group("ui: leave group"); submit { call("group_leave", JSONObject().put("group", group)); groupTick() } }
    /** "Add as friend" on a member of [group]: a signed friend request goes to them over the group's own connection. */
    fun requestFriend(group: String, member: String) { MeshLog.group("ui: add as friend"); submit {
        call("friend_request", JSONObject().put("group", group).put("member", member).put("name", myProfileName()))
        say("Friend request sent"); groupTick() } }
    fun acceptFriend(request: String) { MeshLog.group("ui: accept a friend request"); submit {
        call("friend_accept", JSONObject().put("request", request).put("name", myProfileName())); groupTick() } }
    fun ignoreFriend(request: String) { submit { call("friend_ignore", JSONObject().put("request", request)) } }
    /** Takes a group off this phone only. The other members still list this person: the rules have no leave event. */
    fun leaveGroupHere(group: String) { submit { call("group_leave_local", JSONObject().put("group", group)) } }
    /** Removes a "Waiting to be let in" entry. A real group chat is never removed this way. */
    fun removeWaiting(group: String) { submit { call("group_waiting_remove", JSONObject().put("group", group)) } }
    /** Deletes one message on this phone only. Nothing is sent. */
    fun deleteMessage(contact: String, uiId: Long) { submit { call("delete_message", JSONObject().put("contact", contact).put("ui_id", uiId)) } }
    /** Clears one chat on this phone only. Nothing is sent and the friendship stays. */
    fun clearChat(contact: String) { submit { call("clear_chat", JSONObject().put("contact", contact)) } }
    fun deleteGroupMessage(group: String, id: String) { submit { call("delete_group_message", JSONObject().put("group", group).put("id", id)) } }
    fun clearGroupChat(group: String) { submit { call("clear_group_chat", JSONObject().put("group", group)) } }
    fun markGroupRead(group: String) { submit(silent = true) { call("mark_group_read", JSONObject().put("group", group)) } }
    /** Also called when a chat is opened: the relay connections for a message to this friend are opened ahead of the send. */
    fun markRead(contact: String) { submit(silent = true) { call("mark_read", JSONObject().put("contact", contact)); nostr.warmFor(contact) } }
    /** The Settings switch: with it off nothing here touches the internet. */
    fun switchInternetMessages(on: Boolean) {
        internetOn = on
        flare?.change { it.copy(internetOn = on) }
        main.post { internetMessages = on }
        submit { repository.saveSettings(repository.settings().put("internet", on)); syncWakeUps() }
    }
    /** The Wake-ups setting. UnifiedPush needs a distributor app; without one the choice is refused. */
    fun switchWakeUps(id: String) {
        val choice = WakeUps.of(id)
        if (!choice.available(application)) return
        wakeUpId = choice.id
        main.post { wakeUpChoice = choice.id }
        submit {
            repository.saveSettings(repository.settings().put("wakeups", choice.id))
            WakeUps.all.filter { it.id != choice.id }.forEach { it.stop(application) }
            // Friends are told to stop waking this phone; UnifiedPush tells them the new address once it arrives.
            repository.call("push_endpoint_set", JSONObject().put("url", ""))
            if (choice.id == BuiltInWakeUps.id) newTopic() else {
                wakeTopic = ""
                repository.saveSettings(repository.settings().apply { remove("wake_topic") })
            }
            choice.start(application)
            syncWakeUps()
        }
    }
    /** A fresh topic, saved and given to the endpoint so friends are told the new address. Runs on the worker. */
    private fun newTopic() {
        val topic = WakeTopic.generate()
        wakeTopic = topic
        repository.saveSettings(repository.settings().put("wake_topic", topic))
        repository.call("push_endpoint_set", JSONObject().put("url", WakeTopic.pushUrl(WakeTopic.DEFAULT_SERVER, topic)))
    }
    /** "New address": friends are given a new topic, and the old one stops waking this phone. */
    fun newWakeAddress() {
        if (wakeUpId != BuiltInWakeUps.id) return
        submit { newTopic(); syncWakeUps() }
    }
    /** Built-in wake-ups: through Tor (hides this phone's address from ntfy, more battery) or directly. */
    fun switchWakeViaTor(on: Boolean) {
        wakeTor = on
        main.post { wakeViaTor = on }
        submit { repository.saveSettings(repository.settings().put("wake_tor", on)); syncWakeUps() }
    }
    /** Makes the Built-in listener match the settings: on only with Built-in chosen and Messages over the internet on. */
    fun syncWakeUps() {
        val on = initialized && internetOn && wakeUpId == BuiltInWakeUps.id && WakeTopic.isValid(wakeTopic)
        val config = if (on) BuiltInConfig(wakeTopic, wakeTor, torDir = File(application.noBackupFilesDir, "tor")) else null
        WakeListener.sync(application, config, ::wakeUp, meshRunning = background)
    }
    /** The distributor gave this phone an address (or took it away: empty). Friends paired in person are told. */
    fun pushEndpointChanged(url: String) {
        submit(silent = true) {
            if (wakeUpId != UnifiedPushWakeUps.id && url.isNotEmpty()) return@submit
            runCatching { repository.call("push_endpoint_set", JSONObject().put("url", url)) }
        }
    }
    /** A wake-up arrived: collect at once and stay available for about two minutes. At most once every 30 seconds. */
    fun wakeUp() {
        val now = SystemClock.elapsedRealtime()
        synchronized(this) { if (lastWake >= 0 && now - lastWake < 30_000) return; lastWake = now }
        wakeUntil = now + 120_000
        submit(silent = true) {
            if (!initialized || !internetOn || wakeUpId == JustYap.id) { wakeUntil = 0; return@submit }
            MeshLog.i("internet: woken; collecting now")
            nostr.tick(now = true, wokenAt = now)
        }
    }
    /** The Direct setting. Turning it back on makes a new onion address; turning it off tells friends to forget the old one. */
    fun switchDirect(on: Boolean) {
        directOn = on
        main.post { directMessages = on }
        submit {
            val settings = repository.settings().put("direct", on)
            if (on) { onionGeneration += 1; settings.put("onion_gen", onionGeneration) } else direct.forget()
            repository.saveSettings(settings)
        }
    }
    /** What friends have told this phone, read on the worker at most every five seconds. */
    private fun refreshFriends() {
        val now = SystemClock.elapsedRealtime()
        if (friendCacheAt >= 0 && now - friendCacheAt < 5_000) return
        friendCacheAt = now
        val list = repository.call("friend_endpoints").optJSONObject("data")?.optJSONArray("friends") ?: return
        friendCache = (0 until list.length()).associate { i ->
            val f = list.getJSONObject(i)
            f.getString("contact") to FriendEndpoint(f.text("push"), f.text("onion"), f.text("onion_week"))
        }
    }
    /** An envelope handed over directly through the onion service: true when taken into custody (or already held). Worker round trip, at most 8 seconds. */
    private fun receiveDirect(bytes: ByteArray): Boolean {
        if (!awake || !initialized || bytes.size !in 76..65_536) return false
        val done = java.util.concurrent.CountDownLatch(1)
        val taken = AtomicBoolean(false)
        val queued = submit(silent = true) {
            try {
                if (!awake || !initialized) return@submit
                val known = repository.call("group_label_known", JSONObject().put("bytes", encodeToken(bytes))).optJSONObject("data")?.optBoolean("known") == true
                if (!known) return@submit
                call("receive", JSONObject().put("bytes", encodeToken(bytes)).put("via", "direct"))
                groupTick()
                taken.set(true)
            } finally { done.countDown() }
        }
        return queued && done.await(8, TimeUnit.SECONDS) && taken.get()
    }
    /** The labels to collect between two times (worker thread only). */
    private fun expectedLabels(since: Long, until: Long): List<WantedLabel> {
        val labels = repository.call("expected_labels", JSONObject().put("since", since).put("until", until))
            .optJSONObject("data")?.optJSONArray("labels") ?: return emptyList()
        return List(labels.length()) { labels.getJSONObject(it).let { l -> WantedLabel(l.getString("label"), l.getLong("hour")) } }
    }
    /** An envelope collected from the internet relays: given to the endpoint if its label is ours. False when it could not be queued. */
    private fun receiveNostr(bytes: ByteArray): Boolean {
        if (!awake || !initialized || bytes.size !in 76..65_536) return true
        return submit(silent = true) {
            if (!awake || !initialized) return@submit
            val known = repository.call("group_label_known", JSONObject().put("bytes", encodeToken(bytes))).optJSONObject("data")?.optBoolean("known") == true
            if (!known) return@submit
            call("receive", JSONObject().put("bytes", encodeToken(bytes)).put("via", "internet"))
            groupTick()
        }
    }
    private fun mesh(operation: String, args: JSONObject = JSONObject()): JSONObject = repository.mesh(operation, args)
    private fun acknowledged(key: String, via: String) { submit(silent = true) { call("ack", JSONObject().put("key", key).put("via", via)) } }
    /** Carrier link numbers (worker thread only): one per nearby link while it is up. */
    private val meshLinks = HashMap<String, Int>()
    private var nextMeshLink = 1
    private fun meshLink(peer: MeshHub.Peer): Int = meshLinks.getOrPut(peer.token) {
        val number = nextMeshLink++
        mesh("mesh_link_open", JSONObject().put("link", number)); number
    }
    /** Links that went away release their reservations and leave the waiting line. */
    private fun syncMeshLinks(local: List<MeshHub.Peer>) {
        val live = local.map { it.token }.toSet()
        meshLinks.entries.removeAll { (token, number) ->
            (token !in live).also { gone -> if (gone) { sentOffers.remove(token); mesh("mesh_link_close", JSONObject().put("link", number)) } }
        }
    }
    /** An `ENVELOPE` or `GROUP_ENVELOPE` frame whose stamp and size checks passed. The `ACK` is sent whatever was done with it. */
    private fun envelopeIn(peer: MeshHub.Peer, type: Int, frame: ByteArray, envelope: ByteArray) { submit(silent = true) {
        if (!active || !initialized) return@submit
        // A group envelope is ours when its label belongs to a group this phone holds a key for;
        // a one-to-one envelope when its destination is this phone's route.
        // A one-to-one piece addressed by label to one of this phone's groups is ours as well.
        val labelKnown = { repository.call("group_label_known", JSONObject().put("bytes", encodeToken(envelope))).optJSONObject("data")?.optBoolean("known") == true }
        val mine = if (type == MeshFrames.GROUP_ENVELOPE) labelKnown()
            else envelope.copyOfRange(22, 38).contentEquals(decodeToken(publicState.route)) || labelKnown()
        if (type == MeshFrames.GROUP_ENVELOPE || mine) MeshLog.group("host: ${if (type == MeshFrames.GROUP_ENVELOPE) "group envelope" else "envelope"} from a nearby phone, ${envelope.size} bytes, ours=$mine")
        val result = try {
            mesh("mesh_envelope", JSONObject().put("link", meshLink(peer)).put("type", type).put("bytes", encodeToken(frame)).put("mine", mine))
        } catch (e: Exception) {
            // Which frame was refused, and what it looked like (never its content).
            MeshLog.group("host: frame type $type refused: ${e.message.orEmpty().take(120)}; frame ${frame.size} bytes; envelope ${envelopeShape(envelope)}")
            throw e
        }
        result.text("ack")?.let { peer.send(MeshFrames.ACK, decodeToken(it)) }
        result.text("deliver")?.let {
            MeshLog.group("host: delivering an envelope to the endpoint")
            val got = call("receive", JSONObject().put("bytes", it).put("via", "nearby"))
            if (got.has("dropped")) MeshLog.group("host: the endpoint dropped it: ${got.optString("dropped").take(120)}")
            groupTick()
        }
    } }
    private fun localRecord(peer: MeshHub.Peer, type: Int, bytes: ByteArray) {
        if (!active || !initialized) return
        when (type) {
            MeshFrames.PAIR_FIND, MeshFrames.PAIR_HANDSHAKE, MeshFrames.PAIR_DATA -> {
                // `PAIR_FIND` costs a length check and three compares in the engine, so it has no cap
                // of its own; handshake and data frames do real work and are admission-gated.
                if (type != MeshFrames.PAIR_FIND && !EndpointAdmission.pairing.allow(bytes.size)) return
                MeshLog.pair("received " + when (type) { MeshFrames.PAIR_FIND -> "find"; MeshFrames.PAIR_HANDSHAKE -> "handshake"; else -> "data" } + " ${bytes.size} bytes on link ${pairLinkId(peer)}")
                submit(silent = true) {
                    val data = pairCall("link_frame", JSONObject().put("link", pairLinkId(peer)).put("kind", type)
                        .put("bytes", encodeToken(bytes)).put("my_name", myProfileName()))
                    sendPairFrames(data)
                    if (publicState.contacts.any { it.id == scanTarget } || publicState.joins.any { it.attempt == scanTarget }) main.post { searching = false }
                }
            }
            MeshFrames.ENVELOPE, MeshFrames.GROUP_ENVELOPE -> {
                // Frame: offer ID (8), index (1), given (1), effort stamp (8), envelope.
                if (bytes.size < 18 + 76) return
                val envelope = bytes.copyOfRange(18, bytes.size)
                // One hash: junk without a valid effort stamp is dropped before anything else.
                if (!EffortStamp.valid(envelopeKey(envelope), bytes.copyOfRange(10, 18))) return
                if (!floodGuard.allow(peer.token)) return
                envelopeIn(peer, type, bytes, envelope)
            }
            MeshFrames.OFFER -> submit(silent = true) {
                val result = mesh("mesh_offered", JSONObject().put("link", meshLink(peer)).put("bytes", encodeToken(bytes)))
                result.text("frame")?.let { peer.send(MeshFrames.WANT, decodeToken(it)) }
            }
            MeshFrames.WANT -> submit(silent = true) {
                val result = mesh("mesh_want", JSONObject().put("link", meshLink(peer)).put("bytes", encodeToken(bytes)))
                val frames = result.optJSONArray("frames") ?: return@submit
                for (i in 0 until frames.length()) frames.getJSONObject(i).let { peer.send(it.getInt("type"), decodeToken(it.getString("bytes"))) }
            }
            MeshFrames.ACK -> submit(silent = true) {
                mesh("mesh_ack", JSONObject().put("link", meshLink(peer)).put("bytes", encodeToken(bytes)))
                // A nearby phone took the envelope: it has left this phone, so the message counts as sent.
                val key = ackedKey(peer.token, bytes)
                if (key == null) MeshLog.group("host: ACK received from a nearby phone matches no offer of ours")
                else {
                    MeshLog.group("host: ACK received for entry ${bytes[8].toInt() and 0xff}: a nearby phone took the envelope")
                    call("ack", JSONObject().put("key", encodeToken(key)).put("via", "nearby"))
                }
            }
        }
    }
    /** Length, magic, class, copies, hops and the declared body length against the real one. */
    private fun envelopeShape(raw: ByteArray): String {
        fun at(i: Int) = if (i < raw.size) "%02x".format(raw[i]) else "-"
        val declared = if (raw.size >= 75) java.nio.ByteBuffer.wrap(raw, 71, 4).int.toLong() and 0xffffffffL else -1
        return "len ${raw.size} magic ${at(0)}${at(1)}${at(2)}${at(3)} class ${at(4)} copies ${at(5)} hops ${at(70)} declared body $declared actual ${maxOf(0, raw.size - 75)}"
    }
    /** The last offer sent on each nearby link: its ID and the 48-byte key of each entry (worker thread only). */
    private val sentOffers = HashMap<String, Pair<ByteArray, List<ByteArray>>>()
    private fun rememberOffer(token: String, frame: ByteArray) { offerKeys(frame)?.let { sentOffers[token] = it } }
    /** The key an ACK (offer ID 8, entry index 1) settles, or null when it matches no offer sent on this link. */
    private fun ackedKey(token: String, ack: ByteArray): ByteArray? = acknowledgedKey(sentOffers[token], ack)
    private fun envelopeKey(raw: ByteArray): ByteArray {
        require(raw.size >= 76)
        val normalized = raw.clone(); normalized[70] = 0
        val hash = MessageDigest.getInstance("SHA-256").digest("Yap relay envelope v1\u0000".toByteArray() + normalized)
        return raw.copyOfRange(6, 22) + hash
    }
    private fun pump(force: Boolean = false) {
        if (!awake || !initialized || repository.locked || moved) return
        backupMaintain()
        val nostrOn = internetOn
        if (nostrOn) { nostr.keepReady(); nostr.tick(); refreshFriends() }
        direct.maintain(foreground || SystemClock.elapsedRealtime() < wakeUntil)
        publishDirect()
        val local = radio.connections()
        pairTick()
        if (publicState.groups.isNotEmpty() || publicState.waiting.isNotEmpty() || lastBackupView.returning.isNotEmpty() || lastBackupView.restoredFriends.isNotEmpty()) groupTick()
        syncMeshLinks(local)
        // Before the idle return: stuck attachment deletions are retried with no links and internet off too.
        maintainAttachments { repository.call("attachment_maintain") }
        // Friends flares: queues the next friends' rows and drops expired ones, with or without links or internet.
        if (flarePolicyLast == true || flareHeldView.isNotEmpty()) try { call("flare_pump", JSONObject().put("internet", nostrOn)) } catch (e: Exception) { MeshLog.i("flare pump: ${e.javaClass.simpleName}") }
        if (local.isEmpty() && !nostrOn) return
        if (publicState.queued > 0 || publicState.contacts.any { !it.ready && !it.phase.startsWith("Pairing expired") }) {
            val packets = call("pending", JSONObject().put("force", force)).optJSONArray("packets")
            if (packets != null) for (i in 0 until packets.length()) {
                val packet = packets.getJSONObject(i); val raw = decodeToken(packet.getString("bytes"))
                val key = packet.getString("key")
                // A friends flare uses the internet route only: no stamp, no offer on any nearby link (flare spec 4.2).
                if (packet.optString("route") == "internet") { if (nostrOn) nostr.offer(raw, key, packet.optString("contact")); continue }
                if (local.isNotEmpty() && key !in ownStamps) {
                    // ~0.3-1 s, once per envelope; native then offers it on every link.
                    val stamp = EffortStamp.make(decodeToken(key))
                    while (ownStamps.size >= 2048) ownStamps.remove(ownStamps.keys.first())
                    ownStamps[key] = stamp
                    mesh("mesh_stamp", JSONObject().put("key", key).put("stamp", encodeToken(stamp)))
                }
                if (nostrOn) nostr.offer(raw, key, packet.optString("contact"))
            }
        }
        local.forEach { peer ->
            val link = meshLink(peer)
            mesh("mesh_tick", JSONObject().put("link", link))
            mesh("mesh_offer", JSONObject().put("link", link)).text("frame")
                ?.let {
                    val frame = decodeToken(it)
                    // Offer ID (8), then the entry count (1): how many envelopes this offer holds.
                    if (frame.size > 8) MeshLog.group("host: offer of ${frame[8].toInt() and 0xff} envelope(s) sent to a nearby phone")
                    rememberOffer(peer.token, frame)
                    peer.send(MeshFrames.OFFER, frame)
                }
        }
        val count = mesh("mesh_count").optInt("carried"); main.post { relayQueued = count }
    }
    /** Only for tests that create their own instance; the process-wide one lives until the process ends. */
    fun close() {
        closed.set(true); foreground = false; background = false; radio.close(); flare?.close(); nostr.close(); direct.close(); timer.shutdownNow(); worker.shutdown()
    }
}

/**
 * Asks native to retry any attachment deletion the file system refused. Native limits itself to one real attempt a
 * minute and does nothing when nothing is waiting, so this is cheap on every pump. A failure is logged and ignored;
 * the next minute tries again. It never blocks sending.
 */
internal fun maintainAttachments(maintain: () -> Unit) {
    try { maintain() } catch (error: Exception) { MeshLog.group("attachment upkeep failed: ${error.javaClass.simpleName}") }
}

/** Native calls that put something in the outgoing queue, so it can be posted at once. */
internal val OUTGOING_OPERATIONS = setOf("send", "send_extras", "send_attachment", "group_send", "group_send_extras", "group_send_attachment", "react", "group_react")
/** How long Yap keeps pumping after a message is queued, whether or not it is still open. */
internal const val SEND_GRACE_MS = 30_000L

/** An OFFER frame's ID and entry keys: ID (8), count (1), then per entry key (48), class (1), given (1). Null if malformed. */
internal fun offerKeys(frame: ByteArray): Pair<ByteArray, List<ByteArray>>? {
    if (frame.size < 9) return null
    val count = frame[8].toInt() and 0xff
    if (count == 0 || frame.size != 9 + count * 50) return null
    return frame.copyOfRange(0, 8) to List(count) { i -> frame.copyOfRange(9 + i * 50, 9 + i * 50 + 48) }
}

/** The key an ACK settles in the offer that was sent, or null for another offer or a bad index. */
internal fun acknowledgedKey(offer: Pair<ByteArray, List<ByteArray>>?, ack: ByteArray): ByteArray? {
    if (offer == null || ack.size != 9 || !ack.copyOfRange(0, 8).contentEquals(offer.first)) return null
    return offer.second.getOrNull(ack[8].toInt() and 0xff)
}
