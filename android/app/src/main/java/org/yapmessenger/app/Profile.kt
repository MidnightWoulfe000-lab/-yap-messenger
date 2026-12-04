package org.yapmessenger.app

import android.content.ActivityNotFoundException
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Accent colours people can pick for their avatar. Index 0 is the default. */
internal val AvatarColours = listOf(Lime, Blue, Coral, Color(0xFF7CE0D3), Color(0xFFB794FF), Color(0xFFFFD166))
private val AvatarColourNames = listOf("Lime", "Blue", "Coral", "Teal", "Violet", "Amber")
internal const val MaxProfileName = 30

internal fun avatarColour(index: Int): Color = AvatarColours[index.coerceIn(0, AvatarColours.lastIndex)]

/**
 * The user's own display name and avatar colour. The name is handed to a friend only when they
 * scan this phone's pairing code, so they see who you are. It is not signed and takes no part in
 * pairing or identity checks. With no photo chosen, a picture drawn from the avatar style is sent to
 * friends in the photo's place ([photoFromStyle]); this phone keeps showing the live style.
 */
internal class ProfileStore(context: Context, private val secure: SecureModel? = null) {
    private val appContext = context.applicationContext ?: context
    private val prefs = appContext.getSharedPreferences("yap_profile", Context.MODE_PRIVATE)
    private val photoFile by lazy { File(File(appContext.noBackupFilesDir, "messaging").apply { mkdirs() }, "profile-photo-v2.bin") }
    var name by mutableStateOf(prefs.getString("name", "").orEmpty()); private set
    var colour by mutableIntStateOf(prefs.getInt("colour", 0).coerceIn(0, AvatarColours.lastIndex)); private set
    var avatarShape by mutableIntStateOf(prefs.getInt("avatar_shape", 1).coerceIn(0, AvatarShapeNames.lastIndex)); private set
    var onboarded by mutableStateOf(prefs.getBoolean("onboarded", false)); private set
    private var photoCache: Pair<ByteArray, ImageBitmap?>? = null
    /** The profile photo, kept in the encrypted endpoint database; shown once the identity is open. */
    val photo: ImageBitmap?
        get() {
            // A picture made from the style is not a photo: it is never shown here or offered for removal.
            if (photoFromStyle) return null
            val jpeg = secure?.profileJpeg ?: return null
            photoCache?.let { if (it.first === jpeg) return it.second }
            val bitmap = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap()
            photoCache = jpeg to bitmap
            return bitmap
        }
    /** The picture friends currently get was drawn from the avatar style; it is not a real photo. */
    var photoFromStyle by mutableStateOf(prefs.getBoolean("photo_from_style", false)); private set
    private var sentStyleKey = prefs.getString("style_sent_key", "").orEmpty()
    private val styleLock = Any()
    private var styleGeneration = 0
    private var styleJob: Job? = null
    private var identityLoaded = false
    private val styleScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    var photoSaving by mutableStateOf(false); private set
    var photoError by mutableStateOf(""); private set

    var reduceMotion by mutableStateOf(prefs.getBoolean("reduce_motion", false))
        private set
    var darkModeOverride by mutableStateOf<Boolean?>(
        if (prefs.contains("dark_mode")) prefs.getBoolean("dark_mode", false) else null
    )
        private set

    init {
        // Yap is unreleased: the old photo file (Keystore-wrapped, outside the database) is deleted, not migrated.
        runCatching { photoFile.delete(); File(appContext.filesDir, "profile_photo.jpg").delete() }
    }

    fun updateReduceMotion(enabled: Boolean) {
        reduceMotion = enabled
        prefs.edit().putBoolean("reduce_motion", enabled).apply()
    }

    fun updateDarkMode(enabled: Boolean) {
        darkModeOverride = enabled
        prefs.edit().putBoolean("dark_mode", enabled).apply()
    }

    fun save(newName: String, newColour: Int, newShape: Int = avatarShape) {
        name = newName.trim().take(MaxProfileName)
        colour = newColour.coerceIn(0, AvatarColours.lastIndex)
        avatarShape = newShape.coerceIn(0, AvatarShapeNames.lastIndex)
        prefs.edit().putString("name", name).putInt("colour", colour).putInt("avatar_shape", avatarShape).apply()
        sendStylePictureIfNeeded()
    }

    fun finishOnboarding(newName: String, newColour: Int, newShape: Int = avatarShape) {
        save(newName, newColour, newShape)
        onboarded = true
        prefs.edit().putBoolean("onboarded", true).apply()
        sendStylePictureIfNeeded()
    }

    /** Called once the encrypted identity is open and the stored picture has been read. */
    fun identityOpened() {
        if (identityLoaded) return
        identityLoaded = true
        sendStylePictureIfNeeded()
    }

    /**
     * With no real photo, draws the current avatar style, compresses it and sends it as the profile
     * picture, so friends see the style. Does nothing until the person has finished the welcome
     * screens and the identity is open, never replaces a real photo, and skips a picture friends
     * already have. Drawing happens off the main thread; a newer call replaces an unfinished one.
     */
    fun sendStylePictureIfNeeded(afterPhotoRemoved: Boolean = false) {
        val model = secure ?: return
        if (!identityLoaded || !onboarded) return
        val key = avatarStyleKey(name, colour, avatarShape)
        // The stored picture updates a moment after setProfilePhoto, so a just-removed photo is stated, not read.
        val sent = if (afterPhotoRemoved) SentPicture(false, false, "") else SentPicture(model.profileJpeg != null, photoFromStyle, sentStyleKey)
        if (!shouldSendStylePicture(sent, key)) return
        val (drawnName, drawnColour, drawnShape) = Triple(name, colour, avatarShape)
        val generation = synchronized(styleLock) { ++styleGeneration }
        styleJob?.cancel()
        styleJob = styleScope.launch {
            val jpeg = runCatching { renderAvatarStyleJpeg(drawnName, drawnColour, drawnShape) }.getOrNull() ?: return@launch
            synchronized(styleLock) {
                // A real photo, or a newer style, arrived while this was being drawn.
                if (generation != styleGeneration) return@launch
                // Mark it as generated first, so it is never shown as a real photo, even for a moment.
                photoFromStyle = true
                model.setProfilePhoto(jpeg)
                sentStyleKey = key
                prefs.edit().putBoolean("photo_from_style", true).putString("style_sent_key", key).apply()
            }
        }
    }

    suspend fun savePhotoFromUri(uri: Uri) {
        photoSaving = true
        photoError = ""
        val decoded = withContext(Dispatchers.IO) { decodeAndStoreAvatar(uri) }
        photoSaving = false
        if (decoded == null) photoError = "Could not load that picture. Try another image." else photoFromStyle = false
    }

    /** Removes a real photo; friends then get the avatar style picture instead. */
    fun removePhoto() {
        if (photoFromStyle) { photoError = ""; return }
        synchronized(styleLock) { styleGeneration++ }
        secure?.setProfilePhoto(null)
        sentStyleKey = ""
        prefs.edit().putString("style_sent_key", "").apply()
        photoError = ""
        sendStylePictureIfNeeded(afterPhotoRemoved = true)
    }

    private fun decodeAndStoreAvatar(uri: Uri): ImageBitmap? {
        return try {
            val resolver = appContext.contentResolver
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            var sample = 1
            while (bounds.outWidth / sample > 1024 && bounds.outHeight / sample > 1024) sample *= 2
            val raw = resolver.openInputStream(uri)?.use {
                BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample })
            } ?: return null
            val orientation = resolver.openInputStream(uri)?.use {
                ExifInterface(it).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
            } ?: ExifInterface.ORIENTATION_NORMAL
            val oriented = applyExifOrientation(raw, orientation)
            if (oriented !== raw) raw.recycle()
            val side = minOf(oriented.width, oriented.height)
            val x = (oriented.width - side) / 2
            val y = (oriented.height - side) / 2
            val square = Bitmap.createBitmap(oriented, x, y, side, side)
            if (square !== oriented) oriented.recycle()
            val target = minOf(512, side)
            val scaled = if (side > target) Bitmap.createScaledBitmap(square, target, target, true) else square
            if (scaled !== square) square.recycle()
            val jpeg = encodeUnderLimit(scaled)
            synchronized(styleLock) {
                // A real photo wins: stop any style picture still being drawn, and clear the flag.
                styleGeneration++
                secure?.setProfilePhoto(jpeg)
                sentStyleKey = ""
                prefs.edit().putBoolean("photo_from_style", false).putString("style_sent_key", "").apply()
            }
            photoFromStyle = false
            scaled.asImageBitmap()
        } catch (_: Throwable) {
            null
        }
    }

    private fun applyExifOrientation(bitmap: Bitmap, orientation: Int): Bitmap {
        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> {
                matrix.postRotate(90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_TRANSVERSE -> {
                matrix.postRotate(270f)
                matrix.postScale(-1f, 1f)
            }
            else -> return bitmap
        }
        return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
    }
}

/**
 * Starts the avatar style picture once the encrypted identity is open and the stored photo has been
 * read, so an existing person's friends get it after an update. It waits for the "Identity ready"
 * status, which SecureModel sets after the stored photo is loaded; if that status is overwritten
 * before it is seen, it goes ahead four seconds after the identity appears. Without either, it
 * sends nothing, so it can never replace a photo it has not seen.
 */
@Composable
internal fun StylePictureSync(store: ProfileStore, secure: SecureModel) {
    LaunchedEffect(store, secure) {
        kotlinx.coroutines.coroutineScope {
            launch {
                snapshotFlow { secure.snapshot.identity.isNotEmpty() && secure.status.startsWith("Identity ready") }.first { it }
                store.identityOpened()
            }
            launch {
                snapshotFlow { secure.snapshot.identity.isNotEmpty() }.first { it }
                delay(4000)
                store.identityOpened()
            }
        }
    }
}

@Composable
private fun rememberPickProfilePhoto(store: ProfileStore, onSaved: () -> Unit = {}): () -> Unit {
    val scope = rememberCoroutineScope()
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) scope.launch {
            store.savePhotoFromUri(uri)
            if (store.photo != null) onSaved()
        }
    }
    return {
        try {
            launcher.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        } catch (_: ActivityNotFoundException) {
        }
    }
}

/** A titled card, used for structured sections such as group settings, requests and media. */
@Composable
internal fun FormCard(title: String = "", content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(18.dp)
    Column(
        Modifier.fillMaxWidth()
            .clip(shape)
            .background(YapSheetPalette.SheetSurface, shape)
            .border(1.dp, YapSheetPalette.SheetBorder, shape)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        if (title.isNotEmpty()) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
        }
        content()
    }
}

@Composable
private fun NameField(name: String, onName: (String) -> Unit, placeholder: String = "Your name") {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(YapSheetPalette.SheetSurface)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        contentAlignment = Alignment.CenterStart
    ) {
        if (name.isEmpty()) {
            Text(
                text = placeholder,
                color = YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.bodyMedium
            )
        }
        androidx.compose.foundation.text.BasicTextField(
            value = name,
            onValueChange = { onName(it.take(MaxProfileName)) },
            singleLine = true,
            textStyle = TextStyle(
                color = YapSheetPalette.SheetInk,
                fontSize = 16.sp,
                fontFamily = YapFont
            ),
            cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Your name" }
        )
    }
}

@Composable
internal fun ArrowButton(label: String, onClick: () -> Unit, enabled: Boolean = true, icon: ImageVector = Icons.Default.ArrowForward) {
    YapSheetPrimaryButton(label = label, onClick = onClick, enabled = enabled, icon = icon)
}

private val AvatarPickerOrder = listOf(1, 2, 3, 4, 5, 6, 7, 0)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AvatarPickerSheet(
    reduceMotion: Boolean,
    photo: ImageBitmap?,
    photoSaving: Boolean,
    photoError: String,
    name: String,
    colour: Int,
    avatarShape: Int,
    onSelectShape: (Int) -> Unit,
    onSelectColour: (Int) -> Unit,
    onPickPhoto: () -> Unit,
    onRemovePhoto: () -> Unit,
    onDismiss: () -> Unit
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = YapSheetPalette.SheetWhite,
        contentColor = YapSheetPalette.SheetInk,
        dragHandle = { BottomSheetDefaults.DragHandle(color = YapSheetPalette.SheetHandle) }
    ) {
        AvatarPickerContent(
            reduceMotion = reduceMotion,
            photo = photo,
            photoSaving = photoSaving,
            photoError = photoError,
            name = name,
            colour = colour,
            avatarShape = avatarShape,
            onSelectShape = onSelectShape,
            onSelectColour = onSelectColour,
            onPickPhoto = onPickPhoto,
            onRemovePhoto = onRemovePhoto,
            onDismiss = onDismiss
        )
    }
}

@Composable
internal fun AvatarPickerContent(
    reduceMotion: Boolean,
    photo: ImageBitmap?,
    photoSaving: Boolean,
    photoError: String,
    name: String,
    colour: Int,
    avatarShape: Int,
    onSelectShape: (Int) -> Unit,
    onSelectColour: (Int) -> Unit,
    onPickPhoto: () -> Unit,
    onRemovePhoto: () -> Unit,
    onDismiss: () -> Unit,
    initialShowColours: Boolean = false
) {
    var showColours by remember { mutableStateOf(initialShowColours) }
    val animatedColour by animateColorAsState(
        avatarColour(colour),
        animationSpec = if (reduceMotion) snap() else tween(220),
        label = "avatarColour"
    )
    Column(
        Modifier.fillMaxWidth().padding(bottom = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        YapAvatar(name, size = 88, tint = animatedColour, photo = photo, avatarShape = avatarShape)
        Spacer(Modifier.height(14.dp))
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Row(
                Modifier.weight(1f)
                    .heightIn(min = 48.dp)
                    .clip(RoundedCornerShape(14.dp))
                    .background(YapSheetPalette.SheetSurface)
                    .clickable(enabled = !photoSaving, role = Role.Button, onClick = onPickPhoto)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center
            ) {
                if (photoSaving) {
                    CircularProgressIndicator(Modifier.size(18.dp), color = YapSheetPalette.PillActiveText, strokeWidth = 2.dp)
                } else {
                    Icon(Icons.Outlined.PhotoLibrary, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(18.dp))
                }
                Spacer(Modifier.width(8.dp))
                Text(
                    if (photo != null) "Change picture" else "Add a picture",
                    style = MaterialTheme.typography.titleSmall,
                    color = YapSheetPalette.SheetInk
                )
            }
            if (photo != null) {
                TextButton(
                    onClick = onRemovePhoto,
                    enabled = !photoSaving,
                    modifier = Modifier.heightIn(min = 48.dp),
                    colors = ButtonDefaults.textButtonColors(contentColor = YapSheetPalette.SheetMuted)
                ) { Text("Remove") }
            }
        }
        if (photoError.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            Text(photoError, style = MaterialTheme.typography.bodySmall, color = YapSheetPalette.SheetDanger, modifier = Modifier.padding(horizontal = 24.dp))
        }
        Spacer(Modifier.height(20.dp))
        Text(
            "Choose an avatar",
            style = MaterialTheme.typography.titleMedium,
            color = YapSheetPalette.SheetInk,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp)
        )
        Spacer(Modifier.height(12.dp))
        LazyRow(
            contentPadding = PaddingValues(horizontal = 24.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            items(AvatarPickerOrder, key = { it }) { index ->
                val on = photo == null && avatarShape == index
                val scale by animateFloatAsState(
                    if (on) 1.08f else 1f,
                    animationSpec = if (reduceMotion) snap() else spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium),
                    label = "avatarScale"
                )
                Column(
                    Modifier.widthIn(min = 58.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .selectable(on, role = Role.RadioButton) {
                            if (photo != null) onRemovePhoto()
                            onSelectShape(index)
                            showColours = true
                        }
                        .semantics { contentDescription = AvatarShapeNames[index] }
                        .padding(vertical = 4.dp, horizontal = 2.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Box(
                        Modifier.size(56.dp)
                            .scale(scale)
                            .border(if (on) 2.5.dp else 1.dp, if (on) YapSheetPalette.SheetInk else YapSheetPalette.SheetBorder, CircleShape)
                            .padding(if (on) 3.dp else 1.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        YapAvatar(name = name, size = 50, tint = animatedColour, avatarShape = index)
                    }
                    Text(
                        AvatarShapeNames[index],
                        style = MaterialTheme.typography.labelMedium,
                        color = if (on) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
                        maxLines = 1
                    )
                }
            }
        }
        AnimatedVisibility(
            visible = showColours,
            enter = if (reduceMotion) EnterTransition.None else fadeIn(tween(180)) + expandVertically(spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMediumLow)),
            exit = if (reduceMotion) ExitTransition.None else fadeOut(tween(140)) + shrinkVertically()
        ) {
            Column(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                Text(
                    "Pick a colour",
                    style = MaterialTheme.typography.bodySmall,
                    color = YapSheetPalette.SheetMuted,
                    modifier = Modifier.padding(horizontal = 24.dp)
                )
                Spacer(Modifier.height(10.dp))
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
                    AvatarColours.forEachIndexed { index, swatch ->
                        val on = index == colour
                        val scale by animateFloatAsState(
                            if (on) 1.12f else 1f,
                            animationSpec = if (reduceMotion) snap() else spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium),
                            label = "colourScale"
                        )
                        Box(
                            Modifier.weight(1f)
                                .height(48.dp)
                                .selectable(on, role = Role.RadioButton, onClick = { onSelectColour(index) })
                                .semantics { contentDescription = AvatarColourNames[index] },
                            contentAlignment = Alignment.Center
                        ) {
                            Box(
                                Modifier.size(38.dp)
                                    .scale(scale)
                                    .background(swatch, CircleShape)
                                    .border(if (on) 3.dp else 0.dp, YapSheetPalette.SheetInk, CircleShape),
                                contentAlignment = Alignment.Center
                            ) {
                                if (on) Icon(Icons.Default.Check, null, tint = Ink, modifier = Modifier.size(18.dp))
                            }
                        }
                    }
                }
            }
        }
        Spacer(Modifier.height(22.dp))
        YapSheetPrimaryButton(
            label = "Done",
            onClick = onDismiss,
            modifier = Modifier.padding(horizontal = 24.dp)
        )
    }
}

@Composable
internal fun OnboardingScreen(
    store: ProfileStore,
    enableNearby: () -> Unit,
    initialStep: Int = 0,
    onRequestBackground: () -> Unit = {}
) {
    var showAvatarSheet by rememberSaveable { mutableStateOf(false) }
    val pickPhoto = rememberPickProfilePhoto(store) { showAvatarSheet = false }
    OnboardingContent(
        initialName = store.name,
        initialColour = store.colour,
        initialAvatarShape = store.avatarShape,
        reduceMotion = store.reduceMotion,
        photo = store.photo,
        photoSaving = store.photoSaving,
        photoError = store.photoError,
        onPickPhoto = pickPhoto,
        onRemovePhoto = store::removePhoto,
        onFinish = { newName, newColour, newShape -> store.finishOnboarding(newName, newColour, newShape) },
        enableNearby = enableNearby,
        initialStep = initialStep,
        showAvatarSheet = showAvatarSheet,
        onShowAvatarSheet = { showAvatarSheet = it },
        onRequestBackground = onRequestBackground
    )
}

@Composable
internal fun OnboardingContent(
    initialName: String,
    initialColour: Int,
    initialAvatarShape: Int,
    reduceMotion: Boolean,
    photo: ImageBitmap?,
    photoSaving: Boolean,
    photoError: String,
    onPickPhoto: () -> Unit,
    onRemovePhoto: () -> Unit,
    onFinish: (name: String, colour: Int, avatarShape: Int) -> Unit,
    enableNearby: () -> Unit,
    initialStep: Int = 0,
    showAvatarSheet: Boolean = false,
    onShowAvatarSheet: (Boolean) -> Unit = {},
    onRequestBackground: () -> Unit = {}
) {
    var step by rememberSaveable { mutableIntStateOf(initialStep) }
    var name by rememberSaveable { mutableStateOf(initialName) }
    var colour by rememberSaveable { mutableIntStateOf(initialColour) }
    var avatarShape by rememberSaveable { mutableIntStateOf(initialAvatarShape) }
    var allowNearby by rememberSaveable { mutableStateOf(true) }
    var allowNotifications by rememberSaveable { mutableStateOf(true) }
    var allowBackground by rememberSaveable { mutableStateOf(true) }
    val context = LocalContext.current
    val inspecting = LocalInspectionMode.current

    BackHandler(enabled = step > 0) { step -= 1 }
    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        Column(Modifier.fillMaxSize()) {
            // Compact solid Ink top stage
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 22.dp, vertical = 14.dp)
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { contentDescription = "Step ${step + 1} of 2" },
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    if (step > 0) {
                        IconButton(
                            onClick = { step = 0 },
                            modifier = Modifier.size(36.dp)
                        ) {
                            Icon(
                                Icons.AutoMirrored.Filled.ArrowBack,
                                contentDescription = "Back",
                                tint = YapSheetPalette.StageText
                            )
                        }
                    }
                    repeat(2) { i ->
                        Box(
                            Modifier
                                .weight(1f)
                                .height(4.dp)
                                .clip(CircleShape)
                                .background(if (i <= step) Lime else YapSheetPalette.StageBorder)
                        )
                    }
                    Text(
                        text = "${step + 1}/2",
                        color = YapSheetPalette.StageMuted,
                        style = MaterialTheme.typography.labelSmall,
                        modifier = Modifier.padding(start = 4.dp)
                    )
                }

                Spacer(Modifier.height(14.dp))

                if (step == 0) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp)
                    ) {
                        Text(
                            "Welcome to",
                            style = MaterialTheme.typography.headlineMedium,
                            fontWeight = FontWeight.Bold,
                            color = YapSheetPalette.StageText
                        )
                        Wordmark(38.dp)
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Private, offline-first messaging over nearby mesh.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = YapSheetPalette.StageMuted
                    )
                } else {
                    Text(
                        "Find people nearby",
                        style = MaterialTheme.typography.headlineMedium,
                        fontWeight = FontWeight.Bold,
                        color = YapSheetPalette.StageText
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Grant permissions and background running in one go — no extra pop-ups afterwards.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = YapSheetPalette.StageMuted
                    )
                }
            }

            YapSheetSurface(showHandle = false) {
                Column(
                    Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 22.dp, vertical = 22.dp)
                ) {
                    when (step) {
                        0 -> {
                            Column(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalAlignment = Alignment.CenterHorizontally
                            ) {
                                Box(
                                    Modifier.clickable(
                                        onClickLabel = "Change avatar",
                                        role = Role.Button,
                                        onClick = { onShowAvatarSheet(true) }
                                    ),
                                    contentAlignment = Alignment.BottomEnd
                                ) {
                                    YapAvatar(
                                        name.ifBlank { "You" },
                                        size = 98,
                                        tint = avatarColour(colour),
                                        photo = photo,
                                        avatarShape = avatarShape
                                    )
                                    Box(
                                        Modifier
                                            .size(32.dp)
                                            .clip(CircleShape)
                                            .background(YapSheetPalette.SheetWhite)
                                            .padding(2.dp)
                                            .clip(CircleShape)
                                            .background(Lime),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        if (photoSaving) {
                                            CircularProgressIndicator(Modifier.size(16.dp), color = Ink, strokeWidth = 2.dp)
                                        } else {
                                            Icon(Icons.Outlined.Edit, null, tint = Ink, modifier = Modifier.size(16.dp))
                                        }
                                    }
                                }
                                Spacer(Modifier.height(10.dp))
                                Box(
                                    modifier = Modifier
                                        .clip(RoundedCornerShape(50))
                                        .background(YapSheetPalette.PillIdleBg)
                                        .clickable { onShowAvatarSheet(true) }
                                        .padding(horizontal = 14.dp, vertical = 7.dp)
                                ) {
                                    Text(
                                        "Choose photo or style",
                                        color = YapSheetPalette.SheetInk,
                                        style = MaterialTheme.typography.labelMedium
                                    )
                                }
                            }
                            if (photoError.isNotEmpty()) {
                                Spacer(Modifier.height(10.dp))
                                Text(
                                    photoError,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = YapSheetPalette.SheetDanger,
                                    modifier = Modifier.fillMaxWidth()
                                )
                            }
                            Spacer(Modifier.height(22.dp))
                            YapSheetSectionLabel("Your name")
                            Spacer(Modifier.height(8.dp))
                            NameField(name, { name = it }, placeholder = "How friends will see you")
                            Spacer(Modifier.height(14.dp))
                            YapSheetInfoBanner(
                                "Your name and avatar are sent to friends when they scan your pairing code. Yap is an early experimental build."
                            )
                            Spacer(Modifier.weight(1f, fill = true))
                            Spacer(Modifier.height(20.dp))
                            YapSheetPrimaryButton(
                                label = "Continue",
                                onClick = { step = 1 },
                                enabled = name.isNotBlank(),
                                icon = Icons.Default.ArrowForward
                            )
                        }
                        else -> {
                            YapSheetSectionLabel("Included in setup")
                            Spacer(Modifier.height(8.dp))
                            OnboardingPermissionTile(
                                icon = Icons.Outlined.Bluetooth,
                                title = "Nearby devices",
                                subtitle = "Bluetooth & Wi-Fi to pass messages directly to phones nearby.",
                                badge = "Essential",
                                checked = allowNearby,
                                onCheckedChange = { allowNearby = it }
                            )
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            OnboardingPermissionTile(
                                icon = Icons.Outlined.NotificationsNone,
                                title = "Notifications",
                                subtitle = "Announces new messages and lets you reply while Yap is closed.",
                                badge = "Recommended",
                                checked = allowNotifications,
                                onCheckedChange = { allowNotifications = it }
                            )
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            OnboardingPermissionTile(
                                icon = Icons.Outlined.BatteryChargingFull,
                                title = "Run in background",
                                subtitle = "Asks Android not to pause Yap's battery usage so mesh stays alive.",
                                badge = "One-time",
                                checked = allowBackground,
                                onCheckedChange = { allowBackground = it }
                            )
                            Spacer(Modifier.height(14.dp))
                            YapSheetInfoBanner(
                                "You can change this any time in Settings → Network & connections."
                            )
                            Spacer(Modifier.weight(1f, fill = true))
                            Spacer(Modifier.height(20.dp))
                            YapSheetPrimaryButton(
                                label = if (allowNearby || allowNotifications || allowBackground) "Allow & finish setup" else "Finish without mesh",
                                icon = Icons.Default.Hub,
                                onClick = {
                                    if (!inspecting) {
                                        NotificationSettings.setMessages(context, allowNotifications)
                                        BatteryPrompt.markAsked(context)
                                    }
                                    onFinish(name, colour, avatarShape)
                                    if (allowBackground) onRequestBackground()
                                    if (allowNearby) enableNearby()
                                }
                            )
                            Spacer(Modifier.height(4.dp))
                            YapSheetSecondaryButton(
                                label = "Not now",
                                onClick = {
                                    if (!inspecting) BatteryPrompt.markAsked(context)
                                    onFinish(name, colour, avatarShape)
                                }
                            )
                        }
                    }
                }
            }
        }
    }
    if (showAvatarSheet) {
        AvatarPickerSheet(
            reduceMotion = reduceMotion,
            photo = photo,
            photoSaving = photoSaving,
            photoError = photoError,
            name = name,
            colour = colour,
            avatarShape = avatarShape,
            onSelectShape = { avatarShape = it },
            onSelectColour = { colour = it },
            onPickPhoto = onPickPhoto,
            onRemovePhoto = onRemovePhoto,
            onDismiss = { onShowAvatarSheet(false) }
        )
    }
}

@Composable
private fun OnboardingPermissionTile(
    icon: ImageVector,
    title: String,
    subtitle: String,
    badge: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onCheckedChange(!checked) }
            .padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(
            modifier = Modifier
                .size(44.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(if (checked) YapSheetPalette.PillActiveBg else YapSheetPalette.SheetSurface),
            contentAlignment = Alignment.Center
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = if (checked) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted,
                modifier = Modifier.size(22.dp)
            )
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Text(
                    text = title,
                    color = YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.titleSmall,
                    fontSize = 15.5.sp
                )
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(YapSheetPalette.SheetSurface)
                        .padding(horizontal = 8.dp, vertical = 2.dp)
                ) {
                    Text(
                        text = badge,
                        color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.labelSmall,
                        fontSize = 10.5.sp
                    )
                }
            }
            Text(
                text = subtitle,
                color = YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.bodySmall
            )
        }
        Spacer(Modifier.width(8.dp))
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Ink,
                checkedTrackColor = Lime,
                uncheckedThumbColor = YapSheetPalette.SheetMuted,
                uncheckedTrackColor = YapSheetPalette.SheetSurface,
                uncheckedBorderColor = YapSheetPalette.SheetHandle
            )
        )
    }
}

@Composable
internal fun ProfileScreen(store: ProfileStore, fingerprint: String, back: () -> Unit) {
    var showAvatarSheet by rememberSaveable { mutableStateOf(false) }
    val pickPhoto = rememberPickProfilePhoto(store) { showAvatarSheet = false }
    ProfileContent(
        name = store.name,
        colour = store.colour,
        avatarShape = store.avatarShape,
        reduceMotion = store.reduceMotion,
        photo = store.photo,
        photoSaving = store.photoSaving,
        photoError = store.photoError,
        fingerprint = fingerprint,
        onSaveProfile = { newName, newColour, newShape -> store.save(newName, newColour, newShape) },
        onPickPhoto = pickPhoto,
        onRemovePhoto = store::removePhoto,
        back = back,
        showAvatarSheet = showAvatarSheet,
        onShowAvatarSheet = { showAvatarSheet = it }
    )
}

@Composable
internal fun ProfileContent(
    name: String,
    colour: Int,
    avatarShape: Int,
    reduceMotion: Boolean,
    photo: ImageBitmap?,
    photoSaving: Boolean,
    photoError: String,
    fingerprint: String,
    onSaveProfile: (name: String, colour: Int, avatarShape: Int) -> Unit,
    onPickPhoto: () -> Unit,
    onRemovePhoto: () -> Unit,
    back: () -> Unit,
    showAvatarSheet: Boolean = false,
    onShowAvatarSheet: (Boolean) -> Unit = {}
) {
    var editingName by rememberSaveable { mutableStateOf(false) }
    var draftName by rememberSaveable { mutableStateOf(name) }
    var details by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        Column(Modifier.fillMaxSize()) {
            YapSheetStageHeader(title = "Your profile", back = back)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp, bottom = 18.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Box(
                    Modifier.clickable(onClickLabel = "Change avatar", role = Role.Button, onClick = { onShowAvatarSheet(true) }),
                    contentAlignment = Alignment.BottomEnd
                ) {
                    YapAvatar(name, size = 94, tint = avatarColour(colour), photo = photo, avatarShape = avatarShape)
                    Box(
                        Modifier
                            .size(32.dp)
                            .clip(CircleShape)
                            .background(YapSheetPalette.StageInk)
                            .padding(2.dp)
                            .clip(CircleShape)
                            .background(Lime),
                        contentAlignment = Alignment.Center
                    ) {
                        if (photoSaving) {
                            CircularProgressIndicator(Modifier.size(16.dp), color = Ink, strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Outlined.Edit, null, tint = Ink, modifier = Modifier.size(16.dp))
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                Row(
                    Modifier.heightIn(min = 48.dp).clickable(onClickLabel = "Change name", role = Role.Button) { draftName = name; editingName = true }.padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        name.ifEmpty { "No name set" },
                        style = MaterialTheme.typography.titleLarge,
                        color = if (name.isEmpty()) YapSheetPalette.StageMuted else YapSheetPalette.StageText
                    )
                    Spacer(Modifier.width(8.dp))
                    Icon(Icons.Outlined.Edit, contentDescription = "Change name", tint = Lime, modifier = Modifier.size(20.dp))
                }
                if (photoError.isNotEmpty()) {
                    Spacer(Modifier.height(6.dp))
                    Text(photoError, style = MaterialTheme.typography.bodySmall, color = Coral)
                }
            }

            YapSheetSurface {
                Column(
                    Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 22.dp)
                        .padding(bottom = 24.dp)
                ) {
                    YapSheetActionRow(
                        title = "Advanced details",
                        subtitle = "Your fingerprint",
                        icon = Icons.Outlined.Fingerprint,
                        onClick = { details = !details },
                        trailing = {
                            Icon(
                                if (details) Icons.Default.ExpandLess else Icons.Default.ExpandMore,
                                null,
                                tint = YapSheetPalette.SheetMuted,
                                modifier = Modifier.size(20.dp)
                            )
                        }
                    )
                    AnimatedVisibility(visible = details) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(bottom = 12.dp)
                                .clip(RoundedCornerShape(14.dp))
                                .background(YapSheetPalette.SheetSurface)
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            SelectionContainer {
                                Text(
                                    fingerprint.ifEmpty { "Not available yet" }.chunked(8).joinToString(" "),
                                    color = YapSheetPalette.SheetInk,
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontFamily = FontFamily.Monospace
                                )
                            }
                            Text(
                                "A friend can compare this with what their phone shows to confirm it is really you.",
                                style = MaterialTheme.typography.bodySmall,
                                color = YapSheetPalette.SheetMuted
                            )
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    YapSheetInfoBanner(
                        "Your name is shared only when someone scans your pairing code. Friends see your photo, or your avatar style if you haven't chosen one."
                    )
                }
            }
        }
    }
    if (showAvatarSheet) {
        AvatarPickerSheet(
            reduceMotion = reduceMotion,
            photo = photo,
            photoSaving = photoSaving,
            photoError = photoError,
            name = name,
            colour = colour,
            avatarShape = avatarShape,
            onSelectShape = { onSaveProfile(name, colour, it) },
            onSelectColour = { onSaveProfile(name, it, avatarShape) },
            onPickPhoto = onPickPhoto,
            onRemovePhoto = onRemovePhoto,
            onDismiss = { onShowAvatarSheet(false) }
        )
    }
    if (editingName) {
        val trimmed = draftName.trim()
        val canSave = trimmed.isNotEmpty() && trimmed != name
        AlertDialog(
            onDismissRequest = { editingName = false },
            containerColor = YapSheetPalette.SheetWhite,
            titleContentColor = YapSheetPalette.SheetInk,
            textContentColor = YapSheetPalette.SheetMuted,
            title = { Text(if (name.isEmpty()) "Set your name" else "Change your name") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        "Existing contacts keep the name they saved unless you pair again.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = YapSheetPalette.SheetMuted
                    )
                    NameField(draftName, { draftName = it })
                    Text(
                        "${trimmed.length} / $MaxProfileName",
                        style = MaterialTheme.typography.bodySmall,
                        color = YapSheetPalette.SheetMuted,
                        modifier = Modifier.align(Alignment.End)
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = { onSaveProfile(trimmed, colour, avatarShape); editingName = false },
                    enabled = canSave
                ) { Text("Save name", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold) }
            },
            dismissButton = {
                TextButton(
                    onClick = { editingName = false },
                    colors = ButtonDefaults.textButtonColors(contentColor = YapSheetPalette.SheetMuted)
                ) { Text("Cancel") }
            }
        )
    }
}

/** Plain status line shown beside the Chats filters. [label] reflects only what the transport layer reports. */
@Composable
internal fun ConnectionStatus(label: String, active: Boolean, onClick: () -> Unit) {
    Column(Modifier.heightIn(min = 48.dp).clickable(onClickLabel = "Connections", role = Role.Button, onClick = onClick), verticalArrangement = Arrangement.Center) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(8.dp).background(if (active) Lime else Soft, CircleShape))
            Spacer(Modifier.width(8.dp))
            Text(label, style = MaterialTheme.typography.bodyMedium, color = if (active) Lime else Soft, maxLines = 1)
        }
        Spacer(Modifier.height(8.dp))
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun OnboardingScreenPreview() {
    YapTheme {
        OnboardingContent(
            initialName = "",
            initialColour = 0,
            initialAvatarShape = 1,
            reduceMotion = false,
            photo = null,
            photoSaving = false,
            photoError = "",
            onPickPhoto = {},
            onRemovePhoto = {},
            onFinish = { _, _, _ -> },
            enableNearby = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun OnboardingStep2Preview() {
    YapTheme {
        OnboardingContent(
            initialName = "Alex",
            initialColour = 0,
            initialAvatarShape = 5,
            reduceMotion = false,
            photo = null,
            photoSaving = false,
            photoError = "",
            onPickPhoto = {},
            onRemovePhoto = {},
            onFinish = { _, _, _ -> },
            enableNearby = {},
            initialStep = 1
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ProfileScreenPreview() {
    YapTheme {
        ProfileContent(
            name = "Alex",
            colour = 0,
            avatarShape = 5,
            reduceMotion = false,
            photo = null,
            photoSaving = false,
            photoError = "",
            fingerprint = "A1B2C3D4E5F67890",
            onSaveProfile = { _, _, _ -> },
            onPickPhoto = {},
            onRemovePhoto = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF10141E)
@Composable
fun AvatarPickerSheetPreview() {
    YapTheme {
        Box(Modifier.background(Color(0xFF10141E)).padding(top = 16.dp)) {
            AvatarPickerContent(
                reduceMotion = false,
                photo = null,
                photoSaving = false,
                photoError = "",
                name = "Alex",
                colour = 0,
                avatarShape = 5,
                onSelectShape = {},
                onSelectColour = {},
                onPickPhoto = {},
                onRemovePhoto = {},
                onDismiss = {},
                initialShowColours = true
            )
        }
    }
}
