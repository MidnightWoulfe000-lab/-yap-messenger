package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.VisibilityOff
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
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

internal fun goneIn(ms: Long): String = when {
    ms >= 3_600_000L -> "Gone in ${ms / 3_600_000L} h"
    ms >= 60_000L -> "Gone in ${ms / 60_000L} min"
    else -> "Gone in under a minute"
}

/**
 * The Flare page: the switch, "Hide me now" and, while Enhanced security has Flare off, the way there. Reached by holding "Your
 * flare" on Chats and from Settings. Flares themselves are watched from Chats.
 */
@Composable
internal fun FlareScreen(
    session: FlareSession,
    meshEnabled: Boolean,
    back: () -> Unit,
    /** Opens the Enhanced security page; null where there is no way there. */
    openSecurity: (() -> Unit)? = null,
    /** "Hide me now"; null uses the running app's Flare. */
    hideMeNow: (() -> Unit)? = null
) {
    val context = LocalContext.current
    var message by remember { mutableStateOf("") }
    var notice by remember { mutableStateOf(!FlarePrefs.noticeSeen(context)) }
    var confirmHide by remember { mutableStateOf(false) }
    val on = session.on
    val secure = session.enhancedSecurityOn()
    LaunchedEffect(meshEnabled) { FlareRuntime.nearbyOn = meshEnabled }
    LaunchedEffect(Unit) { while (true) { session.tick(FlareRuntime.nearbyOn); delay(1000) } }

    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Flare", back)
        YapSheetSurface {
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp).padding(bottom = 28.dp)) {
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
                                SwitchResult.On -> { message = ""; FlareRuntime.sync(context, session) }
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
                } else {
                    YapSheetInfoBanner("Posting and receiving are off while \"Turn Flare off\" is on in Enhanced security.", Modifier.padding(vertical = 8.dp), Icons.Outlined.Lock)
                    if (openSecurity != null) TextButton(onClick = openSecurity, Modifier.heightIn(min = 48.dp).testTag("flare-open-security")) {
                        Text("Open Enhanced security", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                    }
                }
                if (message.isNotEmpty()) Text(
                    message, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(vertical = 8.dp).testTag("flare-message")
                )
            }
        }
    }
    if (confirmHide) AlertDialog(
        onDismissRequest = { confirmHide = false },
        title = { Text("Hide me now?") },
        text = { Text("This deletes the flares on this phone and turns Flare off. Copies already on other phones stay there until they expire.") },
        confirmButton = {
            TextButton(onClick = {
                confirmHide = false
                if (hideMeNow != null) hideMeNow() else FlareRuntime.hideMeNow(context, session)
                message = "Done. Flare stays off until you turn it on."
            }, Modifier.heightIn(min = 48.dp).testTag("flare-hide-me-yes")) { Text("Hide me now") }
        },
        dismissButton = { TextButton(onClick = { confirmHide = false }, Modifier.heightIn(min = 48.dp).testTag("flare-hide-me-no")) { Text("Cancel") } }
    )
    if (notice) FlareNoticeDialog { FlarePrefs.setNoticeSeen(context); notice = false }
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

/**
 * The flare just taken: an optional caption, who sees it, then post. The caption band can be dragged up and down, or moved with
 * the two buttons. Both modes at once is allowed with no extra warning.
 */
@Composable
internal fun FlarePostSheet(draft: FlareDraft, onPost: (FlareModes, String, Float) -> Unit, onDiscard: () -> Unit, message: String = "") {
    BackHandler(onBack = onDiscard)
    var nearby by remember { mutableStateOf(false) }
    var friends by remember { mutableStateOf(true) }
    var caption by remember { mutableStateOf("") }
    var position by remember { mutableStateOf(0.85f) }
    val bitmap = rememberFlarePreview(draft)
    val prepare = rememberFlarePrepare(draft)
    // What is shown is drawn by the same code that burns the caption in, so what you see is what is posted.
    val shown = remember(bitmap, caption, position) { if (bitmap != null && FlareCaptions.check(caption) == CaptionCheck.Ok) FlareCaptions.draw(bitmap, caption, position) ?: bitmap else bitmap }
    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().imePadding().testTag("flare-post-sheet")) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onDiscard, Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Throw it away", tint = Color.White) }
            Text("Post a flare", color = Color.White, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        }
        // The controls may take most of the height but never all of it, so that the picture and its caption stay in sight with
        // the keyboard up and large text.
        BoxWithConstraints(Modifier.weight(1f)) {
            val room = maxHeight
            Column {
                var boxHeight by remember { mutableStateOf(1) }
                Box(
                    Modifier.weight(1f).fillMaxWidth().onSizeChanged { boxHeight = it.height.coerceAtLeast(1) }
                        .pointerInput(Unit) { detectVerticalDragGestures { change, _ -> position = (change.position.y / boxHeight).coerceIn(0f, 1f) } },
                    contentAlignment = Alignment.Center
                ) {
                    shown?.let { Image(it.asImageBitmap(), "What you took", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                }
                Column(Modifier.heightIn(max = (room * 0.65f - 72.dp).coerceAtLeast(96.dp)).padding(horizontal = 18.dp, vertical = 8.dp).verticalScroll(rememberScrollState())) {
                    FlareCaptionEditor(caption, { caption = it }, position, { position = it })
                    ModeRow("Everyone nearby", "Under a throwaway name. Gone from other phones after 20 minutes.", nearby, "flare-mode-nearby") { nearby = it }
                    ModeRow("Your friends", "Under your name. They see it for 24 hours.", friends, "flare-mode-friends") { friends = it }
                    Text("Post within 2 minutes of taking it.", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
                }
                // Outside the part that scrolls, so that Post is always in reach, keyboard or not.
                val problem = prepare.error.ifEmpty { message }
                if (problem.isNotEmpty()) Text(problem, color = Coral, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(horizontal = 18.dp).testTag("flare-post-message"))
                Button(onClick = { prepare.run(caption, position) { onPost(FlareModes(nearby, friends), caption, position) } }, enabled = (nearby || friends) && !prepare.busy, modifier = Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, bottom = 8.dp).heightIn(min = 52.dp).testTag("flare-post")) { Text("Post") }
            }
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
