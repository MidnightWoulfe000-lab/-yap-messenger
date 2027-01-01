package org.yapmessenger.app

import android.graphics.Bitmap
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** A photo stays on screen this long before the viewer moves on. */
internal const val FlarePhotoMs = 5_000L
/** How often playback is looked at. */
private const val PlaybackStepMs = 32L
/** With motion off the bar moves in steps this long instead of gliding. */
private const val StillStepMs = 1_000L
private const val ViewerPictureEdge = 1400
private val BarHeight = 3.dp

/** How much of the current bar is filled, 0 to 1 (read by the tests; screen readers are not told). */
internal val FlareProgress = SemanticsPropertyKey<Float>("FlareProgress")

/** As wide as [fraction] of the space, read while measuring. */
private fun Modifier.fillFraction(fraction: () -> Float) = layout { measurable, constraints ->
    val width = (constraints.maxWidth * fraction()).roundToInt()
    val placed = measurable.measure(constraints.copy(minWidth = width, maxWidth = width))
    layout(width, placed.height) { placed.place(0, 0) }
}

/** Whether a screen reader is exploring by touch, in which case nothing advances by itself. */
@Composable
internal fun rememberTouchExploration(): Boolean {
    val context = LocalContext.current
    val manager = remember { context.getSystemService(AccessibilityManager::class.java) }
    var on by remember { mutableStateOf(manager?.isTouchExplorationEnabled == true) }
    DisposableEffect(manager) {
        val listener = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        manager?.addTouchExplorationStateChangeListener(listener)
        onDispose { manager?.removeTouchExplorationStateChangeListener(listener) }
    }
    return on
}

/** Whether Yap is in front: not in the background, and no dialog or menu has taken the window's focus. */
@Composable
internal fun rememberInFront(): Boolean {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var resumed by remember { mutableStateOf(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) }
    DisposableEffect(lifecycle) {
        val observer = LifecycleEventObserver { _, _ -> resumed = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    val focused = LocalWindowInfo.current.isWindowFocused
    return resumed && focused
}

/**
 * Flares full screen on black, one circle after another. [at] says where the viewer is and [move] takes it elsewhere, or closes
 * it when given null. A flare is marked as seen once it is on screen. A stranger's picture is decoded only through its guard.
 */
@Composable
internal fun FlareViewer(
    session: FlareSession,
    stories: FlareStories,
    at: FlareViewing,
    move: (FlareViewing?) -> Unit,
    name: (FlarePost) -> String,
    avatar: @Composable (FlarePost) -> Unit,
    canReply: (FlarePost) -> Boolean,
    reply: (FlarePost) -> Unit,
    save: (FlarePost) -> String,
    hidePoster: (FlarePost) -> Unit,
    touchExploration: Boolean = rememberTouchExploration()
) {
    BackHandler { move(null) }
    // The flare on screen may have expired, been deleted or been hidden since the last frame: nothing of it is drawn again.
    val here = FlareSequence.reconcile(at, stories)
    LaunchedEffect(here) { if (here != at) move(here) }
    val post = here?.let { h -> stories.group(h.key)?.posts?.firstOrNull { it.id == h.id } }
    if (here == null || post == null) { Box(Modifier.fillMaxSize().background(Color.Black)); return }
    val currentStories by rememberUpdatedState(stories)
    val currentAt by rememberUpdatedState(here)
    val next = { move(FlareSequence.next(currentAt, currentStories)) }
    val previous = { move(FlareSequence.previous(currentAt, currentStories)) }
    key(post.id, here.run) {
        FlarePage(session, post, here.order.indexOf(post.id), here.order.size, next, previous, { move(null) },
            name(post), avatar, canReply(post), reply, save, hidePoster, touchExploration)
    }
}

/** One flare: its bars, who it is from, the picture or clip, and what can be done with it. */
@Composable
private fun FlarePage(
    session: FlareSession, post: FlarePost, index: Int, count: Int, next: () -> Unit, previous: () -> Unit, close: () -> Unit,
    name: String, avatar: @Composable (FlarePost) -> Unit, canReply: Boolean, reply: (FlarePost) -> Unit,
    save: (FlarePost) -> String, hidePoster: (FlarePost) -> Unit, exploring: Boolean
) {
    val motion = yapMotionAllowed()
    val inFront = rememberInFront()
    val friend = post.source == FlareSource.Friend && !post.own
    val clip = post.kind == FlareKind.Clip
    var playFailed by remember { mutableStateOf(false) }
    val playable = clip && !playFailed && !post.unplayable && post.file?.let { it.name.endsWith(".mp4") && it.isFile } == true
    var picture by remember { mutableStateOf<Bitmap?>(null) }
    var decoded by remember { mutableStateOf(false) }
    var prepared by remember { mutableStateOf(false) }
    var ended by remember { mutableStateOf(false) }
    var elapsed by remember { mutableLongStateOf(0L) }
    var position by remember { mutableLongStateOf(0L) }
    var duration by remember { mutableLongStateOf(0L) }
    var held by remember { mutableStateOf(false) }
    var stopped by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    var video by remember { mutableStateOf<android.widget.VideoView?>(null) }
    val ready = if (playable) prepared else decoded
    val paused = held || stopped || menu || !inFront

    if (!playable) LaunchedEffect(Unit) {
        val guard = post.guard
        when {
            post.unplayable -> decoded = true
            guard != null -> guard.picture(post, ViewerPictureEdge) { picture = it; decoded = true }
            else -> { picture = withContext(Dispatchers.IO) { flareBitmap(post.file, clip, ViewerPictureEdge) }; decoded = true }
        }
    }
    LaunchedEffect(ready, inFront) { if (ready && inFront && !post.own) session.markSeen(post.id) }
    LaunchedEffect(ready, paused, playable, exploring) {
        if (!ready || paused) return@LaunchedEffect
        if (playable) {
            // The bar follows the player itself, so a clip that stalls does not run on without it.
            while (true) { video?.let { position = it.currentPosition.toLong() }; delay(PlaybackStepMs) }
        } else if (!exploring) {
            var last = withFrameMillis { it }
            while (elapsed < FlarePhotoMs) {
                delay(PlaybackStepMs)
                val now = withFrameMillis { it }
                elapsed += now - last
                last = now
            }
            next()
        }
    }
    LaunchedEffect(ended, exploring) { if (ended && !exploring) next() }

    fun progress(): Float {
        fun part(done: Long, of: Long) = if (of <= 0) 0f else (if (motion) done else done / StillStepMs * StillStepMs).toFloat() / of
        return when {
            ended -> 1f
            playable -> part(position, duration)
            exploring -> 1f
            else -> part(elapsed, FlarePhotoMs)
        }.coerceIn(0f, 1f)
    }
    val playOrPause = if (stopped || ended) "Play" else "Pause"
    fun togglePlay() {
        if (ended) { ended = false; position = 0; video?.seekTo(0); stopped = false; video?.start() } else stopped = !stopped
    }

    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().testTag("flare-viewer")) {
        Row(
            Modifier.fillMaxWidth().padding(start = 10.dp, end = 10.dp, top = 8.dp).testTag("flare-bars")
                .semantics { this[FlareProgress] = progress() },
            horizontalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            repeat(count) { bar ->
                Box(Modifier.weight(1f).height(BarHeight).clip(CircleShape).background(Color.White.copy(alpha = 0.3f))) {
                    // Read while measuring, so that a moving bar does not redraw the whole screen.
                    Box(Modifier.fillMaxHeight().fillFraction { if (bar < index) 1f else if (bar > index) 0f else progress() }.background(Color.White))
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            avatar(post)
            Column(Modifier.weight(1f).padding(start = 10.dp)) {
                Text(name, color = Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() }.testTag("flare-viewer-name"))
                Text((if (post.source == FlareSource.Nearby && !post.own) "Nearby · " else "") + goneIn(session.remaining(post)),
                    color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box {
                IconButton(onClick = { menu = true }, Modifier.size(48.dp).testTag("flare-viewer-menu")) { Icon(Icons.Default.MoreVert, "More", tint = Color.White) }
                DropdownMenu(menu, { menu = false }, containerColor = YapSheetPalette.SheetWhite) {
                    DropdownMenuItem(text = { Text("Save to my phone", color = YapSheetPalette.SheetInk) },
                        onClick = { menu = false; message = save(post) }, modifier = Modifier.testTag("flare-save"))
                    if (post.source == FlareSource.Nearby && !post.own) DropdownMenuItem(text = { Text("Hide this poster", color = YapSheetPalette.SheetDanger) },
                        onClick = { menu = false; hidePoster(post) }, modifier = Modifier.testTag("flare-hide-poster"))
                }
            }
            IconButton(onClick = close, Modifier.size(48.dp).testTag("flare-viewer-close")) { Icon(Icons.Default.Close, "Close", tint = Color.White) }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (playable) {
                val pausedNow by rememberUpdatedState(paused)
                AndroidView(factory = { ctx ->
                    android.widget.VideoView(ctx).apply {
                        setOnPreparedListener {
                            duration = it.duration.toLong().coerceAtLeast(0)
                            // The player is made again when Yap comes back to the front: carry on from where it was.
                            if (position > 0) seekTo(position.toInt())
                            prepared = true
                            if (!pausedNow) start()
                        }
                        setOnCompletionListener { ended = true }
                        setOnErrorListener { _, _, _ -> playFailed = true; post.guard?.reject(post); true }
                        setVideoPath(post.file!!.absolutePath)
                        video = this
                    }
                }, update = { view -> if (prepared && !ended) { if (paused) view.pause() else view.start() } }, modifier = Modifier.fillMaxSize())
            } else {
                picture?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize().testTag("flare-picture"), contentScale = ContentScale.Fit) }
                if (decoded && (clip || picture == null)) Text(
                    if (clip) "Can't play this clip here" else "Can't show this photo here", color = Color.White, style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.background(Color.Black.copy(alpha = 0.6f), YapShapes.Small).padding(12.dp).testTag("flare-cant-play")
                )
            }
            // Over the picture: left half back, right half on, press and hold to pause.
            val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
            val goNext by rememberUpdatedState(next)
            val goPrevious by rememberUpdatedState(previous)
            val description = "${if (clip) "Clip" else "Photo"} ${index + 1} of $count from $name"
            Box(
                Modifier.fillMaxSize().testTag("flare-media")
                    .pointerInput(rtl) {
                        detectTapGestures(
                            onPress = { held = true; try { tryAwaitRelease() } finally { held = false } },
                            // Named so that letting go after holding is not also a tap.
                            onLongPress = {},
                            onTap = { if ((it.x > size.width / 2) != rtl) goNext() else goPrevious() }
                        )
                    }
                    .semantics {
                        contentDescription = description
                        customActions = listOf(
                            CustomAccessibilityAction("Next") { goNext(); true },
                            CustomAccessibilityAction("Previous") { goPrevious(); true },
                            CustomAccessibilityAction(playOrPause) { togglePlay(); true }
                        )
                    }
            )
        }
        if (message.isNotEmpty()) Text(message, color = Color.White, style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.padding(horizontal = 18.dp, vertical = 8.dp).testTag("flare-viewer-message"))
        if (friend && canReply) Button(onClick = { reply(post) }, Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp).heightIn(min = 52.dp).testTag("flare-reply")) {
            Text("Reply to $name", maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}
