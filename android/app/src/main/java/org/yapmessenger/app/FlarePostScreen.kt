package org.yapmessenger.app

import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.os.SystemClock
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.EmojiEmotions
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** The count appears once a caption is within this many characters of the limit. */
private const val CountFrom = 20
/** The time left to post is shown only in this last stretch of the two minutes. */
internal const val FlareLastCallMs = 30_000L
/** How far one "Move up" or "Move down" takes the caption, as a share of the picture. */
private const val CaptionStep = 0.1f

/**
 * The flare just taken, where the camera showed it: the caption is typed onto it and dragged up and down, and one button opens the sheet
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
    var field by remember(draft) { mutableStateOf(TextFieldValue()) }
    val caption = field.text
    var position by remember(draft) { mutableFloatStateOf(0.85f) }
    var editing by remember(draft) { mutableStateOf(false) }
    var choosing by remember(draft) { mutableStateOf(false) }
    var sound by remember(draft) { mutableStateOf(false) }
    // Emoji and stickers live only as long as the draft: nothing but the finished file ever holds them.
    var items by remember(draft) { mutableStateOf(emptyList<FlareItem>()) }
    var picking by remember(draft) { mutableStateOf(false) }
    var held by remember(draft) { mutableStateOf<Int?>(null) }
    var overBin by remember(draft) { mutableStateOf(false) }
    var notice by remember(draft) { mutableStateOf("") }
    var saidStill by remember(draft) { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(notice) { if (notice.isNotEmpty()) { delay(4000); notice = "" } }
    val focus = LocalFocusManager.current
    val prepare = rememberFlarePrepare(draft, codecs)
    val still = rememberFlarePreview(draft)
    var left by remember(draft) { mutableLongStateOf(FlareRules.MAX_CAPTURE_AGE_MS) }
    LaunchedEffect(draft) { while (true) { left = FlareRules.MAX_CAPTURE_AGE_MS - (elapsed() - draft.capturedAtElapsed); delay(1000) } }
    fun edit() { field = field.copy(selection = TextRange(caption.length)); editing = true }
    fun stopEditing() { editing = false; focus.clearFocus() }
    fun up() { position = (position - CaptionStep).coerceAtLeast(0f) }
    fun down() { position = (position + CaptionStep).coerceAtMost(1f) }
    // Back closes the keyboard without telling the app, so a keyboard that goes ends the typing.
    val keyboard = WindowInsets.ime.getBottom(LocalDensity.current)
    var keyboardSeen by remember(draft) { mutableStateOf(false) }
    LaunchedEffect(editing, keyboard > 0) {
        if (!editing) keyboardSeen = false else if (keyboard > 0) keyboardSeen = true else if (keyboardSeen) stopEditing()
    }
    fun sticker(picture: PictureToSend?) {
        scope.launch {
            val made = picture?.takeIf { it.totalBytes <= GifReadMax }?.let { withContext(Dispatchers.Default) { FlareItems.decode(it.bytes) } }
            if (made == null) notice = "That sticker couldn't be used."
            else {
                items = FlareItems.add(items, sticker = made)
                if (!saidStill && FlareItems.animated(picture!!.bytes)) { saidStill = true; notice = "Added as a still picture" }
            }
        }
    }
    LaunchedEffect(friends) { audience = audience.keeping(friends) }
    BackHandler { if (editing) stopEditing() else if (!sending) onDiscard() }

    Box(Modifier.fillMaxSize().background(Ink).pointerInput(Unit) { detectTapGestures { } }.testTag("flare-post-sheet")) {
        // Nothing here makes room for the keyboard: the picture stays put and only the caption moves out of its way.
        Box(Modifier.fillMaxSize().statusBarsPadding().displayCutoutPadding().navigationBarsPadding()
            .then(if (choosing || picking) Modifier.clearAndSetSemantics {} else Modifier)) {
            // The frame is there before the picture has loaded, so that nothing moves when it arrives. A camera held upright gives 9:16.
            val shape = still?.let { it.width.toFloat() / it.height } ?: (9f / 16f)
            FlareFrame(
                shape,
                hint = { FlareHint(clips = true, shown = false) },
                over = { strip ->
                    // Where there is a strip under the picture, the button is centred where the camera's shutter was.
                    if (!editing && held == null) Box(
                        Modifier.align(Alignment.BottomCenter)
                            .then(if (strip != null) Modifier.height(strip).padding(top = flareShutterTop(strip) + 8.dp) else Modifier.padding(bottom = 16.dp))
                    ) {
                        Box(
                            Modifier.size(72.dp).clip(CircleShape).background(Lime)
                                .clickable(role = Role.Button) { choosing = true }
                                .testTag("flare-send").semantics { contentDescription = "Choose who gets it" },
                            contentAlignment = Alignment.Center
                        ) { Icon(Icons.AutoMirrored.Filled.Send, null, tint = Ink, modifier = Modifier.size(30.dp)) }
                    }
                }
            ) {
                var picture by remember { mutableStateOf(IntSize.Zero) }
                var pictureTop by remember { mutableFloatStateOf(0f) }
                val written = FlareCaptions.check(caption) == CaptionCheck.Ok
                val (top, band) = remember(picture, caption, position) { FlareCaptions.band(picture.width, picture.height, caption, position) }
                val window = LocalView.current.rootView
                val lift = if (editing && keyboard > 0) FlareCaptions.lift(top, band, pictureTop, (window.height - keyboard).toFloat()) else 0f
                // The touch handler below outlives the composition, so it reads where the band is now through this.
                val lifted by rememberUpdatedState(lift)
                Box(
                    Modifier.fillMaxSize().clip(YapShapes.Large)
                        .onGloballyPositioned { picture = it.size; pictureTop = it.positionInWindow().y }
                        .testTag("flare-preview")
                        .semantics {
                            contentDescription = if (draft.kind == FlareKind.Clip) "Your clip" else "Your photo"
                            customActions = listOf(CustomAccessibilityAction("Write a caption") { edit(); true })
                        }
                ) {
                    if (still != null) Image(still.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                    // The clip plays over its first frame. It stops while the finished file is made, so as not to compete for the decoder.
                    if (draft.kind == FlareKind.Clip && still != null && !prepare.busy) ClipLoop(draft, sound, shape, clipPlayer)
                    // Drawn by the same code that burns them in, under the caption so that its words stay readable.
                    if (items.isNotEmpty()) Canvas(Modifier.fillMaxSize().testTag("flare-items")) {
                        drawIntoCanvas { FlareItems.paint(it.nativeCanvas, picture.width, picture.height, items) }
                    }
                    FlareItemNodes(items, picture) { items = it }
                    // Drawn by the same code that burns the caption in, so that it lands and wraps as shown.
                    if (editing || written) Canvas(Modifier.fillMaxSize()) {
                        drawIntoCanvas {
                            it.nativeCanvas.save()
                            it.nativeCanvas.translate(0f, -lift)
                            FlareCaptions.paint(it.nativeCanvas, picture.width, picture.height, caption, position, if (editing) field.selection.end else null)
                            it.nativeCanvas.restore()
                        }
                    }
                    if (editing || written) with(LocalDensity.current) {
                        val place = Modifier.offset { IntOffset(0, (top - lift).roundToInt()) }.fillMaxWidth().height(band.toDp())
                        if (editing) CaptionInput(field, { field = it }, ::stopEditing, place)
                        else Box(place.testTag("flare-caption-band").semantics {
                            contentDescription = "Caption: ${FlareCaptions.clean(caption)}"
                            onClick("Edit the caption") { edit(); true }
                            customActions = listOf(
                                CustomAccessibilityAction("Move up") { up(); true },
                                CustomAccessibilityAction("Move down") { down(); true }
                            )
                        })
                    }
                    // Over the text field, so that a touch goes by what is drawn and not by the field's own unseen text.
                    Box(
                        Modifier.fillMaxSize()
                            .pointerInput(draft) {
                                detectVerticalDragGestures { change, _ -> if (!editing) position = (change.position.y / size.height).coerceIn(0f, 1f) }
                            }
                            .pointerInput(draft) {
                                detectTapGestures { tap ->
                                    if (!editing) return@detectTapGestures edit()
                                    val (y, height) = FlareCaptions.band(size.width, size.height, field.text, position)
                                    val from = y - lifted
                                    if (tap.y in from..from + height) field = field.copy(selection = TextRange(FlareCaptions.cursorAt(size.width, field.text, tap.x, tap.y - from)))
                                    else stopEditing()
                                }
                            }
                            // Last, so that it takes a touch on an item before the two above. The caption's band lies over the items.
                            .pointerInput(draft) {
                                flareItemGestures({ items }, { items = it }, ignored = { at ->
                                    val (y, height) = FlareCaptions.band(size.width, size.height, field.text, position)
                                    editing || (FlareCaptions.check(field.text) == CaptionCheck.Ok && at.y in y..y + height)
                                }) { id, over -> held = id; overBin = over }
                            }
                    )
                    if (held != null) Box(
                        Modifier.align(Alignment.BottomCenter).padding(bottom = FlareItems.BIN_BOTTOM_DP.dp).size(FlareItems.BIN_DP.dp)
                            .clip(CircleShape).background(if (overBin) Coral else Ink.copy(alpha = 0.75f)).testTag("flare-bin")
                            .semantics { contentDescription = "Bin"; if (overBin) stateDescription = "Over the bin" },
                        contentAlignment = Alignment.Center
                    ) { Icon(Icons.Outlined.Delete, null, tint = if (overBin) Ink else Color.White) }
                }
            }
            // While an item is dragged the controls make way for the bin.
            if (held == null) Column(Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                OverPicture({ if (!sending) onDiscard() }, "Throw it away", "flare-discard") { Icon(Icons.Default.Close, null, tint = Color.White) }
                Column(Modifier.weight(1f).padding(horizontal = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    val count = FlareCaptions.count(caption)
                    if (editing && count >= FlareCaptions.MAX_CHARS - CountFrom) Pill("$count of ${FlareCaptions.MAX_CHARS}", "flare-caption-count")
                    if (left in 0..FlareLastCallMs) Pill("Post within ${(left + 999) / 1000} s", "flare-time-left")
                }
                if (draft.kind == FlareKind.Clip) OverPicture({ sound = !sound }, if (sound) "Turn sound off" else "Turn sound on", "flare-sound") {
                    Icon(if (sound) Icons.AutoMirrored.Filled.VolumeUp else Icons.AutoMirrored.Filled.VolumeOff, null, tint = Color.White)
                }
                val full = items.size >= FlareItems.MAX
                OverPicture(
                    { if (full) notice = "A flare holds ${FlareItems.MAX} emoji and stickers." else { stopEditing(); picking = true } },
                    "Add an emoji or sticker", "flare-add", state = if (full) "Full, ${FlareItems.MAX} added" else null
                ) { Icon(Icons.Outlined.EmojiEmotions, null, tint = Color.White.copy(alpha = if (full) 0.4f else 1f)) }
                OverPicture({ if (editing) stopEditing() else edit() }, "Write a caption", "flare-aa") {
                    Text("Aa", color = Color.White, style = MaterialTheme.typography.titleLarge)
                }
            }
            if (notice.isNotEmpty()) Box(Modifier.align(Alignment.CenterHorizontally).padding(horizontal = 16.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
                Pill(notice, "flare-item-notice")
            }
            }
        }
        if (picking) FlareItemSheet(
            dismiss = { picking = false },
            emoji = { items = FlareItems.add(items, emoji = it) },
            picture = ::sticker
        )
        if (choosing) FlareAudienceSheet(
            friends = friends, audience = audience, onAudience = { audience = it }, publicUnavailable = publicUnavailable,
            kind = draft.kind, prepare = prepare, problem = prepare.error.ifEmpty { message }, sending = sending,
            // Closing the sheet stops the preparing, so that nothing is ever posted out of sight.
            dismiss = { prepare.cancel(); choosing = false },
            post = {
                val to = audience.recipients(friends)
                val modes = audience.modes(friends).let { if (publicUnavailable != null) it.copy(nearby = false) else it }
                prepare.run(caption, position, items) { onPost(modes, caption, position, to) }
            }
        )
    }
}

/** A round control that stays readable over any picture. */
@Composable
private fun OverPicture(onClick: () -> Unit, label: String, tag: String, state: String? = null, content: @Composable () -> Unit) {
    Box(
        Modifier.padding(4.dp).defaultMinSize(48.dp, 48.dp).clip(CircleShape).background(FlareControlFill)
            .clickable(role = Role.Button, onClick = onClick).testTag(tag).semantics { contentDescription = label; if (state != null) stateDescription = state }
            .padding(horizontal = 6.dp),
        contentAlignment = Alignment.Center
    ) { content() }
}

@Composable
private fun Pill(words: String, tag: String) {
    Text(
        words, color = Color.White, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center,
        modifier = Modifier.padding(2.dp).clip(YapShapes.Small).background(Ink.copy(alpha = 0.7f)).padding(horizontal = 12.dp, vertical = 8.dp).testTag(tag)
    )
}

/**
 * What the keyboard and a screen reader type into while a caption is written on the picture. It shows nothing itself: the words and the
 * cursor on the picture are drawn by [FlareCaptions.paint].
 */
@Composable
private fun CaptionInput(value: TextFieldValue, onValue: (TextFieldValue) -> Unit, done: () -> Unit, modifier: Modifier) {
    val requester = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { requester.requestFocus() } }
    BasicTextField(
        value,
        { typed ->
            val text = FlareCaptions.limit(typed.text.replace('\n', ' '))
            onValue(if (text == typed.text) typed else typed.copy(text = text, selection = TextRange(minOf(typed.selection.end, text.length))))
        },
        singleLine = true, textStyle = TextStyle(color = Color.Transparent), cursorBrush = SolidColor(Color.Transparent),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { done() }),
        modifier = modifier.focusRequester(requester).testTag("flare-caption").semantics { contentDescription = "Caption" }
    )
}

/** A clip playing round and round over its still frame, silent until asked. It covers the picture's shape as the camera's preview did. */
@Composable
private fun ClipLoop(draft: FlareDraft, sound: Boolean, picture: Float, newPlayer: () -> MediaPlayer) {
    var whole by remember(draft) { mutableFloatStateOf(picture) }
    // Two names for one player: [player] is what has to be released, [prepared] what may be started or paused. Asking a player to
    // start while it is still preparing is an error that stops it for good.
    var player by remember(draft) { mutableStateOf<MediaPlayer?>(null) }
    var prepared by remember(draft) { mutableStateOf<MediaPlayer?>(null) }
    val inFront = rememberInFront()
    fun release() { prepared = null; runCatching { player?.release() }; player = null }
    DisposableEffect(draft) { onDispose { release() } }
    LaunchedEffect(prepared, sound) { runCatching { prepared?.setVolume(if (sound) 1f else 0f, if (sound) 1f else 0f) } }
    LaunchedEffect(prepared, inFront) { runCatching { prepared?.let { if (inFront) it.start() else if (it.isPlaying) it.pause() } } }
    FlareCover(whole, Modifier.fillMaxSize()) { sized -> AndroidView(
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
                            made.setOnPreparedListener {
                                if (player !== it) return@setOnPreparedListener
                                if (it.videoWidth > 0 && it.videoHeight > 0) whole = it.videoWidth.toFloat() / it.videoHeight
                                prepared = it
                            }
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
        modifier = sized
    ) }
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
        // Its contents stay above the navigation buttons, on the sheet's own ground; with the keyboard up the sheet has used that room already.
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 20.dp, vertical = 8.dp)) {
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

/** A row with a tick at its end when chosen. "Your friends" partly chosen shows none, and says how many in [stateWords]. */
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
            .triStateToggleable(state, enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .testTag(tag)
            .then(if (stateWords != null) Modifier.semantics { stateDescription = stateWords } else Modifier)
            .padding(horizontal = 18.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        leading()
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (detail != null) Text(detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        }
        // The tick's room is kept either way, so that nothing moves when a row is chosen.
        Box(Modifier.padding(start = 12.dp).size(20.dp)) { if (state == ToggleableState.On) Tick(Modifier.testTag("$tag-tick")) }
    }
}
