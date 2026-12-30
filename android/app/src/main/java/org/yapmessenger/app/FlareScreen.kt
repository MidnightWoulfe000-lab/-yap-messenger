package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** The Flare notice, word for word as the owner approved it (question 8). */
internal const val FlareNoticeText = "Anyone nearby can post. You may see things you don't like. Yap can't stop that."

/** A picture from Yap's own copy of a flare, shrunk for the screen. A clip shows its first frame. */
internal fun flareBitmap(file: File?, clip: Boolean, maxEdge: Int): Bitmap? {
    if (file == null || !file.isFile) return null
    if (clip) {
        val frame = runCatching {
            val retriever = MediaMetadataRetriever()
            try { retriever.setDataSource(file.absolutePath); retriever.getFrameAtTime(0) } finally { retriever.release() }
        }.getOrNull()
        if (frame != null) return frame
    }
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.absolutePath, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > maxEdge) sample *= 2
    return BitmapFactory.decodeFile(file.absolutePath, BitmapFactory.Options().apply { inSampleSize = sample })
}

@Composable
private fun rememberFlareBitmap(file: File?, clip: Boolean, maxEdge: Int): Bitmap? {
    var bitmap by remember(file, clip, maxEdge) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(file, clip, maxEdge) {
        bitmap = withContext(Dispatchers.IO) { flareBitmap(file, clip, maxEdge) }
    }
    return bitmap
}

/** A posted flare's picture. A stranger's media is decoded on the host's bounded worker, never here. */
@Composable
private fun rememberFlareBitmap(post: FlarePost, maxEdge: Int): Bitmap? {
    val guard = post.guard ?: return rememberFlareBitmap(post.file, post.kind == FlareKind.Clip, maxEdge)
    var bitmap by remember(post, maxEdge) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(post, maxEdge) { if (!post.unplayable) guard.picture(post, maxEdge) { bitmap = it } }
    return bitmap
}

internal fun goneIn(ms: Long): String = when {
    ms >= 3_600_000L -> "Gone in ${ms / 3_600_000L} h"
    ms >= 60_000L -> "Gone in ${ms / 60_000L} min"
    else -> "Gone in under a minute"
}

/**
 * The Flare tab: the switch, the feed, and the way to post. [replyable] says whether a friend's flare can open a chat with them.
 * Everything here works on [session]. Flares for friends go over the internet route; flares for people nearby over the mesh.
 */
@Composable
internal fun FlareScreen(
    session: FlareSession,
    meshEnabled: Boolean,
    replyable: (FlarePost) -> Boolean,
    back: () -> Unit,
    openChat: (FlarePost) -> Unit,
    /** Sends a posted flare to friends over the internet route; [done] gets null when it was queued, or the reason. */
    postToFriends: (FlareKind, ByteArray, (String?) -> Unit) -> Unit = { _, _, done -> done("Flares to friends are not available here.") },
    /** Sends a posted flare to the phones linked now; the Long is when it was taken (elapsed time). */
    postNearby: (FlareKind, ByteArray, Long, (String?) -> Unit) -> Unit = { _, _, _, done -> done(FlareHost.NOT_AVAILABLE) },
    /** Opens the Enhanced security page; null where there is no way there. */
    openSecurity: (() -> Unit)? = null,
    /** "Hide me now"; null uses the running app's Flare. */
    hideMeNow: (() -> Unit)? = null
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var viewing by remember { mutableStateOf<String?>(null) }
    var capturing by remember { mutableStateOf(false) }
    var draft by remember { mutableStateOf<FlareDraft?>(null) }
    var message by remember { mutableStateOf("") }
    var notice by remember { mutableStateOf(!FlarePrefs.noticeSeen(context)) }
    var confirmHide by remember { mutableStateOf(false) }
    val on = session.on
    val secure = session.enhancedSecurityOn()
    val posts = session.visible()
    LaunchedEffect(meshEnabled) { FlareRuntime.nearbyOn = meshEnabled }
    LaunchedEffect(Unit) { while (true) { nowMs = System.currentTimeMillis(); session.tick(FlareRuntime.nearbyOn); delay(1000) } }
    LaunchedEffect(posts.size, viewing) { if (!capturing) session.markSeen() }
    LaunchedEffect(Unit) { FlareAlerts.clear(context) }

    BackHandler(enabled = viewing != null && !capturing && draft == null) { viewing = null }

    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        Column(Modifier.fillMaxSize()) {
            YapSheetStageHeader("Flare", back)
            YapSheetSurface(showHandle = false, rise = false, modifier = Modifier.weight(1f)) {
                Column(Modifier.fillMaxSize()) {
                    Column(Modifier.padding(horizontal = 22.dp)) {
                        YapSheetSwitchRow(
                            title = "Flare",
                            subtitle = when {
                                secure -> "Turned off in Enhanced security"
                                !meshEnabled -> "Needs nearby messaging, which is off"
                                else -> "Photos and short clips from people nearby and your friends"
                            },
                            icon = Icons.Outlined.Bolt,
                            checked = on,
                            enabled = !secure && meshEnabled,
                            switchModifier = Modifier.testTag("flare-switch").semantics { contentDescription = "Flare" },
                            onCheckedChange = { want ->
                                if (want) {
                                    when (session.switchOn(meshEnabled)) {
                                        SwitchResult.On -> { FlareRuntime.sync(context, session) }
                                        SwitchResult.NeedsNearbyMessaging -> message = "Turn on nearby messaging first."
                                        SwitchResult.EnhancedSecurity -> message = "Flare is turned off in Enhanced security."
                                    }
                                } else { session.switchOff(); FlareRuntime.sync(context, session) }
                            }
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        if (!secure) {
                            Box(Modifier.testTag("flare-hide-me")) {
                                YapSheetActionRow(
                                    title = "Hide me now",
                                    subtitle = "Delete the flares here and turn Flare off",
                                    icon = Icons.Outlined.VisibilityOff,
                                    onClick = { confirmHide = true }
                                )
                            }
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        }
                    }
                    if (secure) {
                        YapSheetInfoBanner("Posting and receiving are off while \"Turn Flare off\" is on in Enhanced security.", Modifier.padding(horizontal = 22.dp, vertical = 8.dp), Icons.Outlined.Lock)
                        if (openSecurity != null) TextButton(onClick = openSecurity, Modifier.padding(horizontal = 14.dp).heightIn(min = 48.dp).testTag("flare-open-security")) {
                            Text("Open Enhanced security", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                        }
                    }
                    if (message.isNotEmpty()) Text(
                        message, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 22.dp, vertical = 8.dp).testTag("flare-message")
                    )
                    Box(Modifier.weight(1f).fillMaxWidth()) {
                        if (posts.isEmpty()) {
                            Text(
                                if (on) "No flares yet. They appear here when someone nearby or a friend posts." else "Switch Flare on to see what is happening around you.",
                                color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyLarge,
                                modifier = Modifier.padding(28.dp).align(Alignment.TopStart).testTag("flare-empty")
                            )
                        } else {
                            LazyColumn(Modifier.fillMaxSize().testTag("flare-feed"), contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 18.dp, vertical = 8.dp, ), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                items(posts, key = { it.id }) { post -> FlareCard(post, nowMs) { viewing = post.id } }
                                item { Spacer(Modifier.height(96.dp)) }
                            }
                        }
                        if (on && !secure) {
                            Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 18.dp)) {
                                Button(onClick = { message = ""; capturing = true }, Modifier.heightIn(min = 52.dp).testTag("flare-post-button")) {
                                    Icon(Icons.Outlined.Bolt, null); Spacer(Modifier.width(8.dp)); Text("Post a flare")
                                }
                            }
                        }
                    }
                }
            }
        }

        val shown = posts.firstOrNull { it.id == viewing }
        if (shown != null) {
            FlareViewer(
                post = shown, nowMs = nowMs, canReply = replyable(shown),
                close = { viewing = null },
                onSave = { saveFlare(context, shown) { message = it } },
                onHidePoster = { session.hidePoster(shown.posterId); viewing = null; message = "${shown.posterName} is hidden until their name changes." },
                onReply = { viewing = null; openChat(shown) }
            )
        }
        if (capturing) {
            FlareCaptureScreen(
                video = session.clipVideo,
                onTaken = { draft = it; capturing = false },
                onCancel = { capturing = false }
            )
        }
        draft?.let { d ->
            FlarePostSheet(
                draft = d,
                onPost = { modes, caption, position ->
                    scope.launch {
                        // The caption is burned into the photo as it is encoded. In this stage the result has nowhere to go and is discarded.
                        val burned = if (d.kind == FlareKind.Photo && FlareCaptions.check(caption) == CaptionCheck.Ok)
                            withContext(Dispatchers.Default) { FlareCaptions.burnIn(d.file.readBytes(), caption, position) } else null
                        when (session.post(d, modes, caption)) {
                            PostResult.Posted -> {
                                val bytes = burned ?: withContext(Dispatchers.IO) { runCatching { d.file.readBytes() }.getOrNull() }
                                d.file.delete(); draft = null
                                if (bytes == null) message = "Couldn't read what you took."
                                else {
                                    // Each route answers for itself; neither answer says anyone has received it.
                                    val said = LinkedHashMap<String, String>()
                                    fun say(route: String, text: String) { said[route] = text; message = said.values.joinToString(" ") }
                                    val posted = if (burned != null) "Posted with your caption" else "Posted"
                                    message = ""
                                    if (modes.nearby) postNearby(d.kind, bytes, d.capturedAtElapsed) { error -> say("nearby", error ?: "$posted to people nearby.") }
                                    if (modes.friends) postToFriends(d.kind, bytes) { error -> say("friends", error ?: "Sent to your friends.") }
                                }
                            }
                            PostResult.TooOld -> { d.file.delete(); draft = null; message = "That was taken more than 2 minutes ago, so it can't be posted. Take a new one." }
                            PostResult.TooFast -> message = "You can post 2 flares a minute. Try again in a moment."
                            PostResult.FlareOff -> { d.file.delete(); draft = null; message = "Flare is off." }
                            PostResult.NothingChosen -> message = "Choose who sees it."
                            PostResult.ClipNotSupported -> { d.file.delete(); draft = null; message = "This phone can post photos only." }
                            PostResult.CaptionTooLong -> message = "Captions can be up to ${FlareCaptions.MAX_CHARS} characters."
                        }
                    }
                },
                onDiscard = { d.file.delete(); draft = null },
                message = message
            )
        }
        if (confirmHide) AlertDialog(
            onDismissRequest = { confirmHide = false },
            title = { Text("Hide me now?") },
            text = { Text("This deletes the flares on this phone and turns Flare off. Copies already on other phones stay there until they expire.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmHide = false; viewing = null
                    if (hideMeNow != null) hideMeNow() else FlareRuntime.hideMeNow(context, session)
                    message = "Done. Flare stays off until you turn it on."
                }, Modifier.heightIn(min = 48.dp).testTag("flare-hide-me-yes")) { Text("Hide me now") }
            },
            dismissButton = { TextButton(onClick = { confirmHide = false }, Modifier.heightIn(min = 48.dp).testTag("flare-hide-me-no")) { Text("Cancel") } }
        )
        if (notice) FlareNoticeDialog { FlarePrefs.setNoticeSeen(context); notice = false }
    }
}

private fun saveFlare(context: android.content.Context, post: FlarePost, say: (String) -> Unit) {
    if (FlareSaver.needsPicker) { say("Saving needs Android 10 or later on this phone."); return }
    say(if (FlareSaver.saveToGallery(context, post)) "Saved to your phone." else "Couldn't save it.")
}

@Composable
internal fun FlareNoticeDialog(onOk: () -> Unit) {
    AlertDialog(
        onDismissRequest = {},
        title = { Text("Before you start") },
        text = { Text(FlareNoticeText, Modifier.testTag("flare-notice")) },
        confirmButton = { TextButton(onClick = onOk, Modifier.heightIn(min = 48.dp).testTag("flare-notice-ok")) { Text("Got it") } }
    )
}

@Composable
private fun FlareCard(post: FlarePost, nowMs: Long, open: () -> Unit) {
    val bitmap = rememberFlareBitmap(post, 360)
    val friend = post.source == FlareSource.Friend
    val left = (FlareRules.life(post.source) - (nowMs - post.arrivedAt)).coerceAtLeast(0)
    Row(
        Modifier.fillMaxWidth().clip(YapShapes.Medium).background(YapSheetPalette.SheetSurface)
            .clickable(role = Role.Button, onClickLabel = "Open flare", onClick = open)
            .padding(10.dp).testTag("flare-card-${post.id}")
            .semantics { contentDescription = "${post.posterName}, ${if (friend) "friend" else "nearby"}, ${if (post.kind == FlareKind.Clip) "clip" else "photo"}" },
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        Box(Modifier.size(84.dp).clip(YapShapes.Small).background(Surface2), contentAlignment = Alignment.Center) {
            bitmap?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            if (post.kind == FlareKind.Clip) Box(Modifier.size(32.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.55f)), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.PlayArrow, null, tint = Color.White, modifier = Modifier.size(20.dp))
            }
        }
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (friend) YapAvatar(post.posterName, size = 24)
                Text(post.posterName, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium, maxLines = 1)
            }
            Spacer(Modifier.height(4.dp))
            Text(if (friend) "Your friend" else "Nearby", color = if (friend) YapSheetPalette.SheetCobalt else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelLarge)
            Text(goneIn(left), color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
            if (post.unplayable) Text(if (post.kind == FlareKind.Clip) "Can't play this clip here" else "Can't show this photo here", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** A flare full screen on black. Save only on a tap; hide the poster (nearby flares); reply (friends' flares). */
@Composable
internal fun FlareViewer(post: FlarePost, nowMs: Long, canReply: Boolean, close: () -> Unit, onSave: () -> Unit, onHidePoster: () -> Unit, onReply: () -> Unit) {
    BackHandler(onBack = close)
    val clip = post.kind == FlareKind.Clip
    val bitmap = rememberFlareBitmap(post, 1400)
    var playFailed by remember { mutableStateOf(false) }
    val friend = post.source == FlareSource.Friend
    val left = (FlareRules.life(post.source) - (nowMs - post.arrivedAt)).coerceAtLeast(0)
    val playable = clip && post.file?.name?.endsWith(".mp4") == true && !playFailed && !post.unplayable
    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().testTag("flare-viewer").semantics { contentDescription = "Flare viewer" }) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = close, Modifier.size(48.dp).testTag("flare-viewer-close")) { Icon(Icons.Default.Close, "Close", tint = Color.White) }
            Column(Modifier.weight(1f).padding(start = 4.dp)) {
                Text(post.posterName, color = Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 1, modifier = Modifier.semantics { heading() })
                Text(goneIn(left), color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium)
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (playable) {
                AndroidView(factory = { ctx ->
                    android.widget.VideoView(ctx).apply {
                        setVideoPath(post.file!!.absolutePath)
                        setOnPreparedListener { it.isLooping = true; start() }
                        setOnErrorListener { _, _, _ -> playFailed = true; post.guard?.reject(post); true }
                    }
                }, modifier = Modifier.fillMaxSize())
            } else {
                bitmap?.let { Image(it.asImageBitmap(), "The flare", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                if (clip || post.unplayable) Text(if (clip) "Can't play this clip here" else "Can't show this photo here", color = Color.White, style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.background(Color.Black.copy(alpha = 0.6f), YapShapes.Small).padding(12.dp).testTag("flare-cant-play"))
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = onSave, Modifier.weight(1f).heightIn(min = 48.dp).testTag("flare-save")) { Text("Save to my phone", color = Color.White) }
            if (friend && canReply) Button(onClick = onReply, Modifier.weight(1f).heightIn(min = 48.dp).testTag("flare-reply")) { Text("Reply") }
            if (!friend) OutlinedButton(onClick = onHidePoster, Modifier.weight(1f).heightIn(min = 48.dp).testTag("flare-hide-poster")) { Text("Hide this poster", color = Coral) }
        }
    }
}

/**
 * The flare just taken: an optional caption (photos), who sees it, then post. The caption band can be dragged up and down, or moved with
 * the two buttons. Both modes at once is allowed with no extra warning.
 */
@Composable
internal fun FlarePostSheet(draft: FlareDraft, onPost: (FlareModes, String, Float) -> Unit, onDiscard: () -> Unit, message: String = "") {
    BackHandler(onBack = onDiscard)
    var nearby by remember { mutableStateOf(false) }
    var friends by remember { mutableStateOf(true) }
    var caption by remember { mutableStateOf("") }
    var position by remember { mutableStateOf(0.85f) }
    val photo = draft.kind == FlareKind.Photo
    val bitmap = rememberFlareBitmap(draft.file, draft.kind == FlareKind.Clip, 1400)
    // What is shown is drawn by the same code that burns the caption in, so what you see is what is posted.
    val shown = remember(bitmap, caption, position) { if (photo && bitmap != null && FlareCaptions.check(caption) == CaptionCheck.Ok) FlareCaptions.draw(bitmap, caption, position) ?: bitmap else bitmap }
    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().imePadding().testTag("flare-post-sheet")) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onDiscard, Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Throw it away", tint = Color.White) }
            Text("Post a flare", color = Color.White, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        }
        var boxHeight by remember { mutableStateOf(1) }
        Box(
            Modifier.weight(1f).fillMaxWidth().onSizeChanged { boxHeight = it.height.coerceAtLeast(1) }
                .pointerInput(photo) { if (photo) detectVerticalDragGestures { change, _ -> position = (change.position.y / boxHeight).coerceIn(0f, 1f) } },
            contentAlignment = Alignment.Center
        ) {
            shown?.let { Image(it.asImageBitmap(), "What you took", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
        }
        Column(Modifier.padding(horizontal = 18.dp, vertical = 8.dp).verticalScroll(rememberScrollState())) {
            if (photo) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.weight(1f).clip(YapShapes.Medium).background(Color.White.copy(alpha = 0.14f)).padding(horizontal = 16.dp, vertical = 12.dp)) {
                        if (caption.isEmpty()) Text("Add a caption", color = Color.White.copy(alpha = 0.65f), style = MaterialTheme.typography.bodyLarge)
                        BasicTextField(
                            caption, { caption = it.replace('\n', ' ').take(FlareCaptions.MAX_CHARS) }, maxLines = 2,
                            textStyle = MaterialTheme.typography.bodyLarge.copy(color = Color.White), cursorBrush = SolidColor(Lime),
                            modifier = Modifier.fillMaxWidth().testTag("flare-caption").semantics { contentDescription = "Caption" }
                        )
                    }
                    IconButton(onClick = { position = (position - 0.1f).coerceAtLeast(0f) }, Modifier.size(48.dp).testTag("flare-caption-up")) { Icon(Icons.Default.KeyboardArrowUp, "Move the caption up", tint = Color.White) }
                    IconButton(onClick = { position = (position + 0.1f).coerceAtMost(1f) }, Modifier.size(48.dp).testTag("flare-caption-down")) { Icon(Icons.Default.KeyboardArrowDown, "Move the caption down", tint = Color.White) }
                }
                Text("${caption.length} of ${FlareCaptions.MAX_CHARS}. Drag the picture to move the caption.", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 4.dp))
            }
            ModeRow("Everyone nearby", "Under a throwaway name. Gone from other phones after 20 minutes.", nearby, "flare-mode-nearby") { nearby = it }
            ModeRow("Your friends", "Under your name. They see it for 24 hours.", friends, "flare-mode-friends") { friends = it }
            Text("Post within 2 minutes of taking it.", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
            if (message.isNotEmpty()) Text(message, color = Coral, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp).testTag("flare-post-message"))
            Spacer(Modifier.height(10.dp))
            Button(onClick = { onPost(FlareModes(nearby, friends), caption, position) }, enabled = nearby || friends, modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp).testTag("flare-post")) { Text("Post") }
        }
    }
}

@Composable
private fun ModeRow(title: String, detail: String, checked: Boolean, tag: String, set: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable(role = Role.Checkbox) { set(!checked) }.testTag(tag),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Checkbox(checked, null, colors = CheckboxDefaults.colors(checkedColor = Lime, checkmarkColor = Ink, uncheckedColor = Color.White.copy(alpha = 0.7f)))
        Column(Modifier.padding(start = 8.dp)) {
            Text(title, color = Color.White, style = MaterialTheme.typography.titleMedium)
            Text(detail, color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium)
        }
    }
}
