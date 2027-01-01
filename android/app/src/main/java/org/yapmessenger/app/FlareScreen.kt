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
