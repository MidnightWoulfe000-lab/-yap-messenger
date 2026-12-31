package org.yapmessenger.app

import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.util.UUID

/** After a notification is tapped, how long a friend's flare may take to be read back before Yap stays on Chats. */
private const val NotificationWaitMs = 5_000L
private const val ViewerAvatarSize = 36

/** What Flare has on top of the app: the viewer, the camera, the post screen and the first-time notice. */
internal class FlareUi {
    var viewing by mutableStateOf<FlareViewing?>(null)
    var capturing by mutableStateOf(false)
    var draft by mutableStateOf<FlareDraft?>(null)
    /** What to do once the first-time notice has been read; while set, the notice is up. */
    var afterNotice by mutableStateOf<(() -> Unit)?>(null)
        private set
    /** A notification about a friend's flare was tapped. */
    var openFriends by mutableStateOf(false)

    /** Whether something covers the whole app. */
    val covering get() = viewing != null || capturing || draft != null

    /** The notice is read before the camera is first used and before a flare is first watched. */
    fun withNotice(context: android.content.Context, action: () -> Unit) {
        if (FlarePrefs.noticeSeen(context)) action() else afterNotice = action
    }

    fun noticeRead(context: android.content.Context) {
        FlarePrefs.setNoticeSeen(context)
        val then = afterNotice
        afterNotice = null
        then?.invoke()
    }

    fun openCamera(context: android.content.Context) = withNotice(context) { capturing = true }

    fun open(context: android.content.Context, session: FlareSession, key: String) = withNotice(context) {
        viewing = FlareSequence.open(session.stories(), key)
        FlareAlerts.clear(context)
    }
}

/** The row at the top of Chats, or null when Flare is off for any reason. */
internal fun flareRow(context: android.content.Context, session: FlareSession, ui: FlareUi, openPage: () -> Unit): FlareRowModel? =
    if (!session.on) null
    else FlareRowModel(session.stories(), { ui.openCamera(context) }, openPage, { ui.open(context, session, it) })

/**
 * Draws whatever [ui] asks for over the app, and carries a flare from the camera to its routes. [say] shows a short result on
 * Chats. Nothing here says that anyone has received or seen a flare.
 */
@Composable
internal fun FlareOverlays(
    ui: FlareUi,
    session: FlareSession,
    meshEnabled: Boolean,
    /** A friend's chat on this phone; null when they are not a contact here. */
    friendChat: (String) -> ChatSummary?,
    reply: (FlarePost) -> Unit,
    say: (String) -> Unit,
    /** Your own avatar, for the top of the viewer. */
    myAvatar: @Composable (Int) -> Unit,
    /** The friends a friends flare can go to now. */
    friends: List<FlareFriend> = emptyList(),
    /** Why a flare cannot go to this choice of friends, or null. */
    friendsRefusal: (List<String>?) -> String? = { null },
    /** Sends a posted flare to friends over the internet route; [done] gets null when it was queued, or the reason. */
    postToFriends: (FlareKind, ByteArray, List<String>?, (String?) -> Unit) -> Unit,
    /** Sends a posted flare to the phones linked now; the Long is when it was taken (elapsed time). */
    postNearby: (FlareKind, ByteArray, Long, (String?) -> Unit) -> Unit,
    /** Whether the app is still where a tapped notification left it, so that the viewer may open. */
    mayOpenFromNotification: () -> Boolean = { true },
    camera: @Composable (ClipVideo?, (FlareDraft) -> Unit, () -> Unit) -> Unit = { video, taken, cancel -> FlareCaptureScreen(video, taken, cancel) }
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var problem by remember { mutableStateOf("") }
    var awaiting by remember { mutableStateOf(false) }
    LaunchedEffect(meshEnabled) { FlareRuntime.nearbyOn = meshEnabled }
    // Expired flares leave the row and the viewer on time, also without the app's own housekeeping.
    LaunchedEffect(session) { while (true) { delay(1000); if (session.on) session.tick(FlareRuntime.nearbyOn) } }
    val stillThere by rememberUpdatedState(mayOpenFromNotification)
    LaunchedEffect(ui.openFriends) {
        if (!ui.openFriends) return@LaunchedEffect
        val found = withTimeoutOrNull(NotificationWaitMs) { snapshotFlow { FlareSequence.openUnseenFriends(session.stories()) != null }.first { it } } == true
        if (found && stillThere() && !ui.covering) ui.withNotice(context) {
            ui.viewing = FlareSequence.openUnseenFriends(session.stories())
            FlareAlerts.clear(context)
        }
        ui.openFriends = false
    }

    val viewing = ui.viewing
    if (viewing != null) FlareViewer(
        session = session, stories = session.stories(), at = viewing, move = { ui.viewing = it },
        name = { post -> if (post.own || post.source == FlareSource.Nearby) post.posterName else friendChat(post.posterId)?.name ?: post.posterName },
        avatar = { post -> if (post.own) myAvatar(ViewerAvatarSize) else FlareViewerAvatar(post, friendChat) },
        canReply = { post -> !post.own && post.source == FlareSource.Friend && friendChat(post.posterId) != null },
        reply = { post -> ui.viewing = null; reply(post) },
        save = { post -> saveFlare(context, post) },
        hidePoster = { post -> session.hidePoster(post.posterId); ui.viewing = null; say("${post.posterName} is hidden until their name changes.") }
    )
    if (ui.capturing) camera(session.clipVideo, { problem = ""; awaiting = false; ui.draft = it; ui.capturing = false }, { ui.capturing = false })
    ui.draft?.let { d ->
        FlarePostScreen(
            draft = d,
            friends = friends,
            sending = awaiting,
            publicUnavailable = if (meshEnabled) null else "Needs nearby messaging, which is off",
            onPost = { modes, caption, _, to ->
                // A choice that cannot be sent as it stands stops the whole post, its public part too.
                val refusal = if (modes.friends) friendsRefusal(to) else null
                if (refusal != null) problem = refusal else scope.launch {
                    // The post sheet has already made the finished file (size limits met, caption drawn). The camera's original is never read here.
                    val finished = FlareOutgoing.file(d)
                    fun close(message: String) { d.file.delete(); ui.draft = null; say(message) }
                    when (session.post(d, modes, caption)) {
                        PostResult.Posted -> {
                            val ticket = session.ownTicket()
                            val bytes = withContext(Dispatchers.IO) { runCatching { finished.readBytes() }.getOrNull() }
                            fun done() { d.file.delete(); ui.draft = null }
                            if (bytes == null) { done(); say("Couldn't read what you took.") }
                            else {
                                val id = "own-${UUID.randomUUID()}"
                                val extension = if (d.kind == FlareKind.Clip) "mp4" else if (FlareImage.startsAsJpeg(bytes)) "jpg" else "webp"
                                val copy = { runCatching { FlareFiles.newFile(context, extension).also { it.writeBytes(bytes) } }.getOrNull() }
                                // Each route answers for itself; neither answer says anyone has received it.
                                val said = LinkedHashMap<String, String>()
                                fun answer(route: FlareSource, error: String?, words: String) {
                                    if (error == null) session.keepOwn(ticket, id, d.kind, route, copy)
                                    said[route.name] = error ?: words
                                    say(said.values.joinToString(" "))
                                }
                                val posted = if (FlareCaptions.check(caption) == CaptionCheck.Ok) "Posted with your caption" else "Posted"
                                fun nearby() { if (modes.nearby) postNearby(d.kind, bytes, d.capturedAtElapsed) { answer(FlareSource.Nearby, it, "$posted to people nearby.") } }
                                // An empty list is never sent: with nobody ticked the friends route is not used at all.
                                val friendsToo = modes.friends && to?.isEmpty() != true
                                if (friendsToo && to != null) {
                                    // Chosen friends are asked first: if one has gone, nothing is sent and the person chooses again.
                                    awaiting = true
                                    postToFriends(d.kind, bytes, to) { error ->
                                        awaiting = false
                                        if (error == FlareFriendGone) problem = error
                                        else { done(); answer(FlareSource.Friend, error, "Sent to your friends."); nearby() }
                                    }
                                } else {
                                    done()
                                    nearby()
                                    if (friendsToo) postToFriends(d.kind, bytes, null) { answer(FlareSource.Friend, it, "Sent to your friends.") }
                                }
                            }
                        }
                        PostResult.TooOld -> close("That was taken more than 2 minutes ago, so it can't be posted. Take a new one.")
                        PostResult.TooFast -> problem = "You can post 2 flares a minute. Try again in a moment."
                        PostResult.FlareOff -> close("Flare is off.")
                        PostResult.NothingChosen -> problem = "Choose who sees it."
                        PostResult.ClipNotSupported -> close("This phone can post photos only.")
                        PostResult.CaptionTooLong -> problem = "Captions can be up to ${FlareCaptions.MAX_CHARS} characters."
                    }
                }
            },
            onDiscard = { d.file.delete(); ui.draft = null },
            message = problem
        )
    }
    if (ui.afterNotice != null) FlareNoticeDialog { ui.noticeRead(context) }
}

@Composable
private fun FlareViewerAvatar(post: FlarePost, friendChat: (String) -> ChatSummary?) {
    if (post.source == FlareSource.Nearby && !post.own) Box(Modifier.size(ViewerAvatarSize.dp).background(Color.White.copy(alpha = 0.14f), CircleShape), contentAlignment = Alignment.Center) {
        Icon(Icons.Outlined.Bolt, null, tint = Color.White, modifier = Modifier.size(20.dp))
    } else {
        val chat = friendChat(post.posterId)
        YapAvatar(chat?.name ?: post.posterName, size = ViewerAvatarSize, photo = chat?.photo)
    }
}

private fun saveFlare(context: android.content.Context, post: FlarePost): String = when {
    FlareSaver.needsPicker -> "Saving needs Android 10 or later on this phone."
    FlareSaver.saveToGallery(context, post) -> "Saved to your phone."
    else -> "Couldn't save it."
}
