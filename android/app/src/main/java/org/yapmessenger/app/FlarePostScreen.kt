package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.os.SystemClock
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Remove
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.delay

/** The count appears once a caption is within this many characters of the limit. */
private const val CountFrom = 20
/** The time left to post is shown only in this last stretch of the two minutes. */
internal const val FlareLastCallMs = 30_000L
/** How far one tap of a move button takes the caption, as a share of the picture. */
private const val CaptionStep = 0.1f

/**
 * The flare just taken, filling the screen: the caption is typed onto it and dragged up and down, and one button opens the sheet
 * that says who gets it. [onPost] is called only once the finished file has been made; its last value is the chosen friends' ids,
 * or null for all of them.
 */
@Composable
internal fun FlarePostScreen(
    draft: FlareDraft,
    onPost: (FlareModes, String, Float, List<String>?) -> Unit,
    onDiscard: () -> Unit,
    message: String = "",
    friends: List<FlareFriend> = emptyList(),
    /** Why posting to people nearby cannot be chosen, or null. */
    publicUnavailable: String? = null,
    elapsed: () -> Long = SystemClock::elapsedRealtime,
    /** The post is on its way to chosen friends and their answer is awaited: nothing can be changed meanwhile. */
    sending: Boolean = false,
    codecs: () -> List<ClipVideo> = FlareOutgoing::codecs,
    /** The player for the clip on this screen; tests watch the one they give. */
    clipPlayer: () -> MediaPlayer = ::MediaPlayer
) {
    var audience by remember(draft) { mutableStateOf(FlareAudience()) }
    var caption by remember(draft) { mutableStateOf("") }
    var position by remember(draft) { mutableFloatStateOf(0.85f) }
    var editing by remember(draft) { mutableStateOf(false) }
    var choosing by remember(draft) { mutableStateOf(false) }
    var sound by remember(draft) { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    val prepare = rememberFlarePrepare(draft, codecs)
    val still = rememberFlarePreview(draft)
    // What is shown is drawn by the same code that burns the caption in, so what you see is what is posted.
    val captioned = remember(still, caption, position) { still?.let { if (FlareCaptions.check(caption) == CaptionCheck.Ok) FlareCaptions.draw(it, caption, position) else it } }
    var left by remember(draft) { mutableLongStateOf(FlareRules.MAX_CAPTURE_AGE_MS) }
    LaunchedEffect(draft) { while (true) { left = FlareRules.MAX_CAPTURE_AGE_MS - (elapsed() - draft.capturedAtElapsed); delay(1000) } }
    fun stopEditing() { editing = false; focus.clearFocus() }
    fun up() { position = (position - CaptionStep).coerceAtLeast(0f) }
    fun down() { position = (position + CaptionStep).coerceAtMost(1f) }
    LaunchedEffect(friends) { audience = audience.keeping(friends) }
    BackHandler { if (editing) stopEditing() else if (!sending) onDiscard() }

    Box(Modifier.fillMaxSize().background(Ink).pointerInput(Unit) { detectTapGestures { } }.testTag("flare-post-sheet")) {
        Column(Modifier.fillMaxSize().statusBarsPadding().displayCutoutPadding().navigationBarsPadding().imePadding()
            .then(if (choosing) Modifier.clearAndSetSemantics {} else Modifier)) {
            Box(Modifier.weight(1f).fillMaxWidth()) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    val picture = captioned
                    if (picture != null) Box(
                        Modifier.aspectRatio(picture.width.toFloat() / picture.height).clip(YapShapes.Large)
                            .pointerInput(Unit) { detectVerticalDragGestures { change, _ -> position = (change.position.y / size.height).coerceIn(0f, 1f) } }
                            .pointerInput(Unit) { detectTapGestures { editing = true } }
                            .testTag("flare-preview")
                            .semantics {
                                contentDescription = if (draft.kind == FlareKind.Clip) "Your clip" else "Your photo"
                                customActions = listOf(
                                    CustomAccessibilityAction("Write a caption") { editing = true; true },
                                    CustomAccessibilityAction("Move the caption up") { up(); true },
                                    CustomAccessibilityAction("Move the caption down") { down(); true }
                                )
                            }
                    ) {
                        Image(picture.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                        // The clip plays over its first frame. It stops while the finished file is made, so as not to compete for the decoder.
                        if (draft.kind == FlareKind.Clip && !prepare.busy) ClipLoop(draft, sound, caption, position, picture.width, picture.height, clipPlayer)
                    }
                }
                Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OverPicture({ if (!sending) onDiscard() }, "Throw it away", "flare-discard") { Icon(Icons.Default.Close, null, tint = Color.White) }
                    Spacer(Modifier.weight(1f))
                    if (left in 0..FlareLastCallMs) Text(
                        "Post within ${(left + 999) / 1000} s", color = Color.White, style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.clip(YapShapes.Small).background(Ink.copy(alpha = 0.7f)).padding(horizontal = 12.dp, vertical = 8.dp).testTag("flare-time-left")
                    )
                    Spacer(Modifier.weight(1f))
                    if (draft.kind == FlareKind.Clip) OverPicture({ sound = !sound }, if (sound) "Turn sound off" else "Turn sound on", "flare-sound") {
                        Icon(if (sound) Icons.AutoMirrored.Filled.VolumeUp else Icons.AutoMirrored.Filled.VolumeOff, null, tint = Color.White)
                    }
                    OverPicture({ if (editing) stopEditing() else editing = true }, "Write a caption", "flare-aa") {
                        Text("Aa", color = Color.White, style = MaterialTheme.typography.titleLarge)
                    }
                }
                if (!editing) Box(
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp).size(72.dp).clip(CircleShape).background(Lime)
                        .clickable(role = Role.Button) { choosing = true }
                        .testTag("flare-send").semantics { contentDescription = "Choose who gets it" },
                    contentAlignment = Alignment.Center
                ) { Icon(Icons.AutoMirrored.Filled.Send, null, tint = Ink, modifier = Modifier.size(30.dp)) }
            }
            if (editing) CaptionBar(caption, { caption = it }, ::up, ::down) { stopEditing() }
        }
        if (choosing) FlareAudienceSheet(
            friends = friends, audience = audience, onAudience = { audience = it }, publicUnavailable = publicUnavailable,
            kind = draft.kind, prepare = prepare, problem = prepare.error.ifEmpty { message }, sending = sending,
            // Closing the sheet stops the preparing, so that nothing is ever posted out of sight.
            dismiss = { prepare.cancel(); choosing = false },
            post = {
                val to = audience.recipients(friends)
                val modes = audience.modes(friends).let { if (publicUnavailable != null) it.copy(nearby = false) else it }
                prepare.run(caption, position) { onPost(modes, caption, position, to) }
            }
        )
    }
}

/** A round control that stays readable over any picture. */
@Composable
private fun OverPicture(onClick: () -> Unit, label: String, tag: String, content: @Composable () -> Unit) {
    Box(
        Modifier.padding(4.dp).defaultMinSize(48.dp, 48.dp).clip(CircleShape).background(FlareControlFill)
            .clickable(role = Role.Button, onClick = onClick).testTag(tag).semantics { contentDescription = label },
        contentAlignment = Alignment.Center
    ) { content() }
}

/** The caption's field, docked above the keyboard while the picture above shows the words as they will be burned in. */
@Composable
private fun CaptionBar(caption: String, onCaption: (String) -> Unit, up: () -> Unit, down: () -> Unit, done: () -> Unit) {
    val requester = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { requester.requestFocus() } }
    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp)) {
        Box(Modifier.fillMaxWidth().clip(YapShapes.Medium).background(Color.White.copy(alpha = 0.14f)).padding(horizontal = 16.dp, vertical = 12.dp)) {
            if (caption.isEmpty()) Text("Add a caption", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyLarge)
            BasicTextField(
                caption, { onCaption(FlareCaptions.limit(it.replace('\n', ' '))) }, maxLines = 2,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = Color.White), cursorBrush = SolidColor(Lime),
                modifier = Modifier.fillMaxWidth().focusRequester(requester).testTag("flare-caption").semantics { contentDescription = "Caption" }
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = up, Modifier.size(48.dp).testTag("flare-caption-up")) { Icon(Icons.Default.KeyboardArrowUp, "Move the caption up", tint = Color.White) }
            IconButton(onClick = down, Modifier.size(48.dp).testTag("flare-caption-down")) { Icon(Icons.Default.KeyboardArrowDown, "Move the caption down", tint = Color.White) }
            val count = FlareCaptions.count(caption)
            Box(Modifier.weight(1f).padding(horizontal = 8.dp)) {
                if (count >= FlareCaptions.MAX_CHARS - CountFrom) Text("$count of ${FlareCaptions.MAX_CHARS}", color = Color.White, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.testTag("flare-caption-count"))
            }
            TextButton(onClick = done, Modifier.heightIn(min = 48.dp).testTag("flare-caption-done")) { Text("Done", color = Lime, fontWeight = FontWeight.Bold) }
        }
    }
}

/** A clip playing round and round over its still frame, silent until asked, with the caption drawn over it. */
@Composable
private fun ClipLoop(draft: FlareDraft, sound: Boolean, caption: String, position: Float, width: Int, height: Int, newPlayer: () -> MediaPlayer) {
    // Two names for one player: [player] is what has to be released, [prepared] what may be started or paused. Asking a player to
    // start while it is still preparing is an error that stops it for good.
    var player by remember(draft) { mutableStateOf<MediaPlayer?>(null) }
    var prepared by remember(draft) { mutableStateOf<MediaPlayer?>(null) }
    val inFront = rememberInFront()
    fun release() { prepared = null; runCatching { player?.release() }; player = null }
    DisposableEffect(draft) { onDispose { release() } }
    LaunchedEffect(prepared, sound) { runCatching { prepared?.setVolume(if (sound) 1f else 0f, if (sound) 1f else 0f) } }
    LaunchedEffect(prepared, inFront) { runCatching { prepared?.let { if (inFront) it.start() else if (it.isPlaying) it.pause() } } }
    AndroidView(
        factory = { context ->
            TextureView(context).apply {
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, w: Int, h: Int) {
                        release()
                        val made = newPlayer()
                        runCatching {
                            made.setDataSource(draft.file.absolutePath)
                            made.setSurface(Surface(texture))
                            made.isLooping = true
                            // Starting and the volume are left to the effects above, which know what is wanted now.
                            made.setOnPreparedListener { if (player === it) prepared = it }
                            // A clip that cannot be played here leaves the still frame in view.
                            made.setOnErrorListener { it, _, _ -> if (prepared === it) prepared = null; it.reset(); true }
                            made.prepareAsync()
                            player = made
                        }.onFailure { made.release() }
                    }
                    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, w: Int, h: Int) {}
                    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean { release(); return true }
                    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {}
                }
            }
        },
        modifier = Modifier.fillMaxSize()
    )
    val band = remember(caption, position, width, height) {
        if (FlareCaptions.check(caption) != CaptionCheck.Ok) null
        else Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { FlareCaptions.paint(Canvas(it), width, height, caption, position) }
    }
    if (band != null) Image(band.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
}

/** Who gets the flare: the same sheet, search box, rows and ticks as Forward. */
@Composable
private fun FlareAudienceSheet(
    friends: List<FlareFriend>,
    audience: FlareAudience,
    onAudience: (FlareAudience) -> Unit,
    publicUnavailable: String?,
    kind: FlareKind,
    prepare: FlarePrepare,
    problem: String,
    sending: Boolean,
    dismiss: () -> Unit,
    post: () -> Unit
) {
    var query by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    val shown = remember(friends, query) { FlareAudience.matching(friends, query) }
    LaunchedEffect(prepare.busy) { if (prepare.busy) focus.clearFocus() }
    YapBottomSheet("Who gets it", dismiss, full = searching) { _ ->
        SheetSearchBox(query, { query = it; searching = true }, "Search friends", Modifier.testTag("flare-search"))
        LazyColumn(Modifier.weight(1f).testTag("flare-audience")) {
            if (query.isBlank()) {
                item(key = "public") {
                    PickRow(
                        ToggleableState(audience.public && publicUnavailable == null), "Public flare", publicUnavailable ?: "Everyone nearby, for 20 minutes",
                        "flare-pick-public", enabled = publicUnavailable == null && !prepare.busy, onClick = { onAudience(audience.togglePublic()) }
                    ) { RoundIcon(Icons.Outlined.Bolt) }
                }
                if (friends.isNotEmpty()) item(key = "all") {
                    val tick = audience.tick(friends)
                    PickRow(
                        when (tick) { FriendsTick.All -> ToggleableState.On; FriendsTick.Some -> ToggleableState.Indeterminate; FriendsTick.None -> ToggleableState.Off },
                        "Your friends", if (friends.size == 1) "1 friend, for 24 hours" else "All ${friends.size} friends, for 24 hours",
                        "flare-pick-all", enabled = !prepare.busy,
                        stateWords = if (tick == FriendsTick.Some) "${audience.chosenCount(friends)} of ${friends.size} chosen" else null,
                        onClick = { onAudience(audience.toggleAll(friends)) }
                    ) { RoundIcon(Icons.Outlined.Groups) }
                }
                if (friends.isEmpty()) item(key = "none") {
                    Text("You have no friends to send to yet.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(24.dp))
                }
            } else if (shown.isEmpty()) item(key = "no-match") {
                Text("No friends found", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(24.dp))
            }
            items(shown, key = { "friend:${it.id}" }) { friend ->
                PickRow(
                    ToggleableState(friend.id in audience.ticked), friend.name, null, "flare-pick-${friend.id}", enabled = !prepare.busy,
                    onClick = { onAudience(audience.toggle(friend.id, friends)) }
                ) { YapAvatar(friend.name, size = 48, shape = CircleShape, photo = friend.photo) }
            }
        }
        // The footer stays put under the list.
        // Its ground runs under the navigation buttons and its contents stay above them; with the keyboard up the sheet has used that room already.
        Column(Modifier.fillMaxWidth().background(YapSheetPalette.SheetSurface).navigationBarsPadding().padding(horizontal = 20.dp, vertical = 8.dp)) {
            if (problem.isNotEmpty()) Text(
                problem, color = YapSheetPalette.SheetDanger, style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(bottom = 4.dp).testTag("flare-post-message").semantics { liveRegion = LiveRegionMode.Polite }
            )
            if (prepare.busy) Row(Modifier.fillMaxWidth().testTag("flare-preparing"), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(if (kind == FlareKind.Clip) "Getting your clip ready" else "Getting your photo ready", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium)
                    Spacer(Modifier.height(6.dp))
                    val done = YapSheetPalette.PillActiveText
                    val track = YapSheetPalette.SheetHandle
                    if (kind == FlareKind.Clip) LinearProgressIndicator(progress = { prepare.progress }, modifier = Modifier.fillMaxWidth(), color = done, trackColor = track, drawStopIndicator = {})
                    else LinearProgressIndicator(Modifier.fillMaxWidth(), color = done, trackColor = track)
                }
                TextButton(onClick = { prepare.cancel() }, Modifier.heightIn(min = 48.dp).testTag("flare-preparing-cancel")) { Text("Cancel", color = YapSheetPalette.PillActiveText) }
            }
            val ready = !prepare.busy && !sending && (audience.modes(friends).let { it.friends || (it.nearby && publicUnavailable == null) })
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    audience.summary(friends), color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium,
                    maxLines = 3, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(end = 12.dp).testTag("flare-summary")
                )
                Box(
                    Modifier.size(56.dp).clip(CircleShape).background(if (ready) Lime else YapSheetPalette.SheetHandle)
                        .clickable(enabled = ready, role = Role.Button, onClick = post)
                        .testTag("flare-post").semantics { contentDescription = "Post"; if (!ready) disabled() },
                    contentAlignment = Alignment.Center
                ) { Icon(Icons.AutoMirrored.Filled.Send, null, tint = if (ready) Ink else YapSheetPalette.SheetMuted) }
            }
        }
    }
}

@Composable
private fun RoundIcon(icon: androidx.compose.ui.graphics.vector.ImageVector) {
    Box(Modifier.size(48.dp).background(YapSheetPalette.PillIdleBg, CircleShape), contentAlignment = Alignment.Center) {
        Icon(icon, null, tint = YapSheetPalette.SheetInk)
    }
}

/** A row that is ticked, unticked or, for "Your friends", partly ticked. The tick says so as well as the colour. */
@Composable
private fun PickRow(
    state: ToggleableState,
    title: String,
    detail: String?,
    tag: String,
    enabled: Boolean,
    onClick: () -> Unit,
    stateWords: String? = null,
    leading: @Composable () -> Unit
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp)
            .background(if (state == ToggleableState.On) YapSheetPalette.PillActiveBg else Color.Transparent)
            .triStateToggleable(state, enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .testTag(tag)
            .then(if (stateWords != null) Modifier.semantics { stateDescription = stateWords } else Modifier)
            .padding(horizontal = 18.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box {
            leading()
            if (state == ToggleableState.On) Tick(Modifier.align(Alignment.BottomEnd))
            if (state == ToggleableState.Indeterminate) Box(Modifier.align(Alignment.BottomEnd).size(20.dp).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.Remove, null, tint = Ink, modifier = Modifier.size(14.dp))
            }
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (detail != null) Text(detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        }
    }
}
