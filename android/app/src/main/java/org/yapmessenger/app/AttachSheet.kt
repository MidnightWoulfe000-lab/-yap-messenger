package org.yapmessenger.app

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.outlined.AudioFile
import androidx.compose.material.icons.outlined.CameraAlt
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.KeyboardActions
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * The attach sheet: the paperclip opens it. Buttons for Gallery, Camera, Files and Audio sit at the top and always work. Under them
 * is a grid of the latest photos and videos on the phone, which needs the media permission; it is asked for only when the sheet
 * first opens, nothing is read until the sheet is open, and nothing leaves the phone unless it is sent.
 */

/** The most pictures or videos that can be chosen in the grid for one send. */
internal const val MaxPickedMedia = 10
private const val GridShown = 60

/** One photo or video in the grid. [durationMs] is zero for a photo. */
internal class MediaItem(val uri: Uri, val video: Boolean, val durationMs: Long, val addedAt: Long)

/** What this phone lets Yap see of its photos and videos. [Partial] is Android 14's "only the photos you chose". */
internal enum class MediaAccess { Full, Partial, None }

/** The permissions that are asked for on this version of Android, in the order they are requested. */
internal fun mediaPermissions(sdk: Int = Build.VERSION.SDK_INT): Array<String> = when {
    sdk >= 34 -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO, "android.permission.READ_MEDIA_VISUAL_USER_SELECTED")
    sdk >= 33 -> arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)
    else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
}

/** How much of the gallery the granted permissions allow. Pure, so it can be tested for every Android version. */
internal fun mediaAccessFrom(sdk: Int, granted: Set<String>): MediaAccess = when {
    sdk >= 33 && Manifest.permission.READ_MEDIA_IMAGES in granted && Manifest.permission.READ_MEDIA_VIDEO in granted -> MediaAccess.Full
    sdk >= 34 && "android.permission.READ_MEDIA_VISUAL_USER_SELECTED" in granted -> MediaAccess.Partial
    sdk >= 33 && (Manifest.permission.READ_MEDIA_IMAGES in granted || Manifest.permission.READ_MEDIA_VIDEO in granted) -> MediaAccess.Partial
    sdk < 33 && Manifest.permission.READ_EXTERNAL_STORAGE in granted -> MediaAccess.Full
    else -> MediaAccess.None
}

internal fun mediaAccess(context: Context): MediaAccess = mediaAccessFrom(
    Build.VERSION.SDK_INT,
    mediaPermissions().filter { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }.toSet()
)

/** Adds or takes away [item] from the chosen list. A new one is refused (the list is unchanged) once [max] are chosen. */
internal fun <T> toggledSelection(chosen: List<T>, item: T, max: Int = MaxPickedMedia): List<T> =
    if (item in chosen) chosen - item else if (chosen.size >= max) chosen else chosen + item

/** The latest photos and videos, newest first. Reads only what the person has allowed; call it off the main thread. */
internal fun loadRecentMedia(context: Context, limit: Int = GridShown): List<MediaItem> {
    val resolver = context.contentResolver
    fun read(table: Uri, video: Boolean): List<MediaItem> = try {
        val projection = if (video) arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DATE_ADDED, MediaStore.Video.VideoColumns.DURATION)
        else arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DATE_ADDED)
        val out = ArrayList<MediaItem>()
        resolver.query(table, projection, null, null, "${MediaStore.MediaColumns.DATE_ADDED} DESC")?.use { c ->
            while (c.moveToNext() && out.size < limit) {
                out += MediaItem(ContentUris.withAppendedId(table, c.getLong(0)), video, if (video) c.getLong(2) else 0L, c.getLong(1))
            }
        }
        out
    } catch (_: Exception) { emptyList() }
    return (read(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, false) + read(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, true))
        .sortedByDescending { it.addedAt }.take(limit)
}

/** A small picture for a grid tile, or null if there is none. Call it off the main thread. */
internal fun loadTile(context: Context, item: MediaItem, edge: Int): Bitmap? = try {
    if (Build.VERSION.SDK_INT >= 29) context.contentResolver.loadThumbnail(item.uri, Size(edge, edge), null)
    else if (item.video) null
    else {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(item.uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= edge) sample *= 2
        context.contentResolver.openInputStream(item.uri)?.use { BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample }) }
    }
} catch (_: Throwable) { null }

/** What the attach sheet can do. Each button hands over to the screen that owns the picker or camera. */
internal class AttachChoices(
    val gallery: () -> Unit,
    val camera: () -> Unit,
    val files: () -> Unit,
    val audio: () -> Unit,
    /** Sends the chosen photos and videos, then the caption (if any) as a message. */
    val send: (List<Uri>, String) -> Unit
)

private const val PrefsName = "yap_attach"
private const val AskedKey = "asked_media"

// ---------------------------------------------------------------- the sheet itself

private val RestHeight = 0.6f

/**
 * A bottom sheet in the same style as the forward sheet: it rises over a dimmed screen to about 60% of the height, can be dragged up to
 * full height or down to close, and is closed by the dim area or the back button. With system animations off it appears at once.
 */
@Composable
internal fun YapSheet(label: String, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val motion = systemMotionEnabled()
    var shown by remember { mutableStateOf(!motion) }
    val scope = rememberCoroutineScope()
    val fraction = remember { Animatable(RestHeight) }
    LaunchedEffect(Unit) { shown = true }
    fun leave() { scope.launch { shown = false; if (motion) delay(260); onDismiss() } }
    BackHandler { leave() }
    BoxWithConstraints(Modifier.fillMaxSize().semantics { paneTitle = label }) {
        val fullPx = with(LocalDensity.current) { maxHeight.toPx() }
        AnimatedVisibility(shown, enter = if (motion) fadeIn(tween(200)) else EnterTransition.None, exit = if (motion) fadeOut(tween(200)) else ExitTransition.None) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f))
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClickLabel = "Close") { leave() }
            )
        }
        AnimatedVisibility(
            shown, Modifier.align(Alignment.BottomCenter),
            enter = if (motion) slideInVertically(spring(dampingRatio = 0.84f, stiffness = Spring.StiffnessMediumLow)) { it } else EnterTransition.None,
            exit = if (motion) slideOutVertically(tween(240, easing = FastOutLinearInEasing)) { it } else ExitTransition.None
        ) {
            Surface(
                Modifier.fillMaxWidth().height(maxHeight * fraction.value).imePadding(),
                shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), color = YapSheetPalette.SheetWhite, shadowElevation = 16.dp
            ) {
                Column(Modifier.fillMaxSize()) {
                    Box(
                        Modifier.fillMaxWidth().height(28.dp)
                            .semantics { contentDescription = "Drag to resize or close" }
                            .pointerInput(fullPx) {
                                detectVerticalDragGestures(
                                    onDragEnd = {
                                        val v = fraction.value
                                        scope.launch {
                                            when {
                                                v < 0.45f -> leave()
                                                v > 0.8f -> fraction.animateTo(1f)
                                                else -> fraction.animateTo(RestHeight)
                                            }
                                        }
                                    }
                                ) { change, dy ->
                                    change.consume()
                                    scope.launch { fraction.snapTo((fraction.value - dy / fullPx).coerceIn(0.3f, 1f)) }
                                }
                            },
                        contentAlignment = Alignment.Center
                    ) { Box(Modifier.width(38.dp).height(4.dp).clip(RoundedCornerShape(50)).background(YapSheetPalette.SheetHandle)) }
                    content()
                }
            }
        }
    }
}

@Composable
private fun SheetButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Column(
        modifier.heightIn(min = 72.dp).clip(RoundedCornerShape(16.dp)).clickable(role = Role.Button, onClick = onClick).padding(vertical = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Box(Modifier.size(48.dp).background(YapSheetPalette.PillIdleBg, CircleShape), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = YapSheetPalette.PillActiveText)
        }
        Spacer(Modifier.height(4.dp))
        Text(label, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelMedium)
    }
}

/** The paperclip's sheet: four buttons at the top and the latest photos and videos below. */
@Composable
internal fun AttachSheet(
    choices: AttachChoices,
    onDismiss: () -> Unit,
    // How the sheet finds out what it may see, and what it shows. The phone's real answers are the defaults; tests give their own.
    accessNow: (Context) -> MediaAccess = ::mediaAccess,
    loadMedia: (Context) -> List<MediaItem> = { loadRecentMedia(it) }
) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences(PrefsName, Context.MODE_PRIVATE) }
    var access by remember { mutableStateOf(accessNow(context)) }
    var items by remember { mutableStateOf<List<MediaItem>>(emptyList()) }
    var chosen by remember { mutableStateOf(listOf<Uri>()) }
    var caption by remember { mutableStateOf("") }
    var askedAt by remember { mutableLongStateOf(0L) }
    var overLimit by remember { mutableStateOf(false) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        access = accessNow(context)
        // Android shows no dialog once a permission has been refused twice: then the only way is the app's own settings page.
        if (access == MediaAccess.None && System.currentTimeMillis() - askedAt < 400) {
            runCatching { context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        }
    }
    fun ask() { askedAt = System.currentTimeMillis(); request.launch(mediaPermissions()) }
    // Asked once, the first time the sheet opens. After that the note's button asks again.
    LaunchedEffect(Unit) {
        if (access != MediaAccess.Full && !prefs.getBoolean(AskedKey, false)) { prefs.edit().putBoolean(AskedKey, true).apply(); ask() }
    }
    LaunchedEffect(access) { items = if (access == MediaAccess.None) emptyList() else withContext(Dispatchers.IO) { loadMedia(context) } }
    YapSheet("Attach", onDismiss) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
            SheetButton(Icons.Outlined.Image, "Gallery", Modifier.weight(1f)) { onDismiss(); choices.gallery() }
            SheetButton(Icons.Outlined.CameraAlt, "Camera", Modifier.weight(1f)) { onDismiss(); choices.camera() }
            SheetButton(Icons.Outlined.Description, "Files", Modifier.weight(1f)) { onDismiss(); choices.files() }
            SheetButton(Icons.Outlined.AudioFile, "Audio", Modifier.weight(1f)) { onDismiss(); choices.audio() }
        }
        if (access != MediaAccess.Full) Row(
            Modifier.fillMaxWidth().padding(horizontal = 22.dp, vertical = 4.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically
        ) {
            Text(
                if (access == MediaAccess.None) "Allow access to show your latest photos here. The buttons above still work."
                else "Only the photos you allowed are shown.",
                color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f)
            )
            TextButton(onClick = { ask() }) { Text(if (access == MediaAccess.None) "Allow access" else "Choose more photos", color = YapSheetPalette.PillActiveText) }
        }
        if (overLimit) Text("You can choose up to $MaxPickedMedia at a time.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium,
            modifier = Modifier.padding(horizontal = 22.dp))
        Box(Modifier.weight(1f).fillMaxWidth()) {
            if (items.isNotEmpty()) LazyVerticalGrid(
                GridCells.Fixed(3), Modifier.fillMaxSize().semantics { contentDescription = "Latest photos and videos" },
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(3.dp), verticalArrangement = Arrangement.spacedBy(3.dp)
            ) {
                items(items, key = { it.uri.toString() }) { item ->
                    val at = chosen.indexOf(item.uri)
                    MediaTile(item, selectedAs = if (at >= 0) at + 1 else 0) {
                        val next = toggledSelection(chosen, item.uri)
                        overLimit = next == chosen && item.uri !in chosen
                        chosen = next
                    }
                }
            }
        }
        if (chosen.isNotEmpty()) Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Row(
                Modifier.weight(1f).clip(RoundedCornerShape(24.dp)).background(YapSheetPalette.SheetSurface).padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(Modifier.weight(1f)) {
                    if (caption.isEmpty()) Text("Add a caption…", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                    BasicTextField(
                        caption, { caption = it.take(500) }, maxLines = 3,
                        textStyle = TextStyle(color = YapSheetPalette.SheetInk, fontSize = 15.sp),
                        cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Default),
                        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Caption" }
                    )
                }
            }
            FilledIconButton(
                onClick = { choices.send(chosen, caption.trim()); onDismiss() },
                modifier = Modifier.size(48.dp), shape = CircleShape,
                colors = IconButtonDefaults.filledIconButtonColors(containerColor = Lime, contentColor = Ink)
            ) { Icon(Icons.AutoMirrored.Filled.Send, if (chosen.size == 1) "Send 1 selected" else "Send ${chosen.size} selected", Modifier.size(22.dp)) }
        }
    }
}

@Composable
private fun MediaTile(item: MediaItem, selectedAs: Int, onClick: () -> Unit) {
    val context = LocalContext.current
    var tile by remember(item.uri) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(item.uri) { tile = withContext(Dispatchers.IO) { loadTile(context, item, 256) } }
    val what = if (item.video) "Video ${formatDuration(item.durationMs)}" else "Photo"
    Box(
        Modifier.aspectRatio(1f).clip(RoundedCornerShape(6.dp)).background(YapSheetPalette.SheetSurface)
            .toggleableTile(selectedAs > 0, what, onClick)
    ) {
        tile?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        if (item.video) Text(
            formatDuration(item.durationMs), color = Color.White, style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.align(Alignment.BottomStart).padding(4.dp).background(Color.Black.copy(alpha = 0.6f), RoundedCornerShape(6.dp)).padding(horizontal = 5.dp, vertical = 1.dp)
        )
        if (selectedAs > 0) {
            Box(Modifier.fillMaxSize().background(Lime.copy(alpha = 0.22f)))
            Text(
                "$selectedAs", color = Ink, style = MaterialTheme.typography.labelMedium, fontSize = 12.sp,
                modifier = Modifier.align(Alignment.TopEnd).padding(5.dp).size(22.dp).background(Lime, CircleShape).wrapContentSize(Alignment.Center)
            )
        }
    }
}

private fun Modifier.toggleableTile(selected: Boolean, what: String, onClick: () -> Unit): Modifier =
    this.clickable(role = Role.Checkbox, onClickLabel = if (selected) "Unselect" else "Select", onClick = onClick)
        .semantics { contentDescription = what; this.selected = selected; stateDescription = if (selected) "Selected" else "Not selected" }
