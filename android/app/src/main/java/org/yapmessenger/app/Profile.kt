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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.Dispatchers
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
 * pairing or identity checks. The colour stays on this phone.
 */
internal class ProfileStore(context: Context) {
    private val appContext = context.applicationContext ?: context
    private val prefs = appContext.getSharedPreferences("yap_profile", Context.MODE_PRIVATE)
    private val photoFile by lazy { File(File(appContext.noBackupFilesDir, "messaging").apply { mkdirs() }, "profile-photo-v2.bin") }
    var name by mutableStateOf(prefs.getString("name", "").orEmpty()); private set
    var colour by mutableIntStateOf(prefs.getInt("colour", 0).coerceIn(0, AvatarColours.lastIndex)); private set
    var avatarShape by mutableIntStateOf(prefs.getInt("avatar_shape", 1).coerceIn(0, AvatarShapeNames.lastIndex)); private set
    var onboarded by mutableStateOf(prefs.getBoolean("onboarded", false)); private set
    var photo by mutableStateOf<ImageBitmap?>(loadPhoto()); private set
    var photoSaving by mutableStateOf(false); private set
    var photoError by mutableStateOf(""); private set

    var reduceMotion by mutableStateOf(prefs.getBoolean("reduce_motion", false))
        private set

    /**
     * The photo is encrypted with AES-256-GCM under a random key that Android Keystore wraps (the
     * same way as the database keys), so no picture is left readable on the phone. It is not
     * inside the endpoint database: the profile opens before the identity does.
     */
    private fun photoKey() = javax.crypto.spec.SecretKeySpec(
        KeystoreDatabaseKeys(appContext).key("profile-photo", create = true).chunked(2).map { it.toInt(16).toByte() }.toByteArray(), "AES")

    private fun loadPhoto(): ImageBitmap? = try {
        // Yap is unreleased: the old plain photo file is deleted, not migrated.
        File(appContext.filesDir, "profile_photo.jpg").delete()
        if (photoFile.isFile) {
            val bytes = photoFile.readBytes()
            val cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(javax.crypto.Cipher.DECRYPT_MODE, photoKey(), javax.crypto.spec.GCMParameterSpec(128, bytes.copyOfRange(0, 12)))
            cipher.updateAAD("Yap profile photo v2".toByteArray())
            val jpeg = cipher.doFinal(bytes.copyOfRange(12, bytes.size))
            BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap()
        } else null
    } catch (_: Throwable) {
        null
    }

    fun updateReduceMotion(enabled: Boolean) {
        reduceMotion = enabled
        prefs.edit().putBoolean("reduce_motion", enabled).apply()
    }

    fun save(newName: String, newColour: Int, newShape: Int = avatarShape) {
        name = newName.trim().take(MaxProfileName)
        colour = newColour.coerceIn(0, AvatarColours.lastIndex)
        avatarShape = newShape.coerceIn(0, AvatarShapeNames.lastIndex)
        prefs.edit().putString("name", name).putInt("colour", colour).putInt("avatar_shape", avatarShape).apply()
    }

    fun finishOnboarding(newName: String, newColour: Int, newShape: Int = avatarShape) {
        save(newName, newColour, newShape)
        onboarded = true
        prefs.edit().putBoolean("onboarded", true).apply()
    }

    suspend fun savePhotoFromUri(uri: Uri) {
        photoSaving = true
        photoError = ""
        val decoded = withContext(Dispatchers.IO) { decodeAndStoreAvatar(uri) }
        photoSaving = false
        if (decoded != null) {
            photo = decoded
        } else {
            photoError = "Could not load that picture. Try another image."
        }
    }

    fun removePhoto() {
        try {
            if (photoFile.exists()) photoFile.delete()
        } catch (_: Throwable) {
        }
        photo = null
        photoError = ""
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
            val jpeg = java.io.ByteArrayOutputStream().also { scaled.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
            val cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(javax.crypto.Cipher.ENCRYPT_MODE, photoKey())
            cipher.updateAAD("Yap profile photo v2".toByteArray())
            val temp = File(photoFile.parentFile, "profile-photo-v2.tmp")
            FileOutputStream(temp).use { out -> out.write(cipher.iv + cipher.doFinal(jpeg)) }
            if (!temp.renameTo(photoFile)) {
                photoFile.delete()
                temp.renameTo(photoFile)
            }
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

/** A titled card, the building block of the setup and profile screens. */
@Composable
internal fun FormCard(title: String = "", content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().yapCard(20.dp).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (title.isNotEmpty()) Text(title, style = MaterialTheme.typography.titleMedium, color = White)
        content()
    }
}

/** One permission Yap asks for, rendered as an open row without card chrome. */
@Composable
private fun PermissionRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, why: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.size(48.dp)
                .background(Lime.copy(alpha = 0.12f), RoundedCornerShape(14.dp))
                .border(1.dp, Lime.copy(alpha = 0.28f), RoundedCornerShape(14.dp)),
            contentAlignment = Alignment.Center
        ) {
            Icon(icon, null, tint = Lime, modifier = Modifier.size(24.dp))
        }
        Spacer(Modifier.width(16.dp))
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = White)
            Text(why, style = MaterialTheme.typography.bodyMedium, color = Soft)
        }
    }
}

@Composable
private fun NameField(name: String, onName: (String) -> Unit) {
    OutlinedTextField(
        value = name,
        onValueChange = { onName(it.take(MaxProfileName)) },
        singleLine = true,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Your name" },
        placeholder = { Text("Your name", color = Soft.copy(alpha = 0.7f)) },
        shape = RoundedCornerShape(16.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedTextColor = White,
            unfocusedTextColor = White,
            focusedContainerColor = Color(0xFF111520),
            unfocusedContainerColor = Color(0xFF111520),
            focusedBorderColor = Lime,
            unfocusedBorderColor = Surface2,
            cursorColor = Lime
        )
    )
}

@Composable
internal fun ArrowButton(label: String, onClick: () -> Unit, enabled: Boolean = true, icon: androidx.compose.ui.graphics.vector.ImageVector = Icons.Default.ArrowForward) {
    Button(onClick = onClick, enabled = enabled, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)) {
        Text(label, style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.width(10.dp))
        Icon(icon, null, modifier = Modifier.size(20.dp))
    }
}

private val AvatarPickerOrder = listOf(1, 2, 3, 4, 5, 6, 7, 0)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AvatarPickerSheet(
    store: ProfileStore,
    name: String,
    colour: Int,
    avatarShape: Int,
    onSelectShape: (Int) -> Unit,
    onSelectColour: (Int) -> Unit,
    onPickPhoto: () -> Unit,
    onDismiss: () -> Unit
) {
    var showColours by remember { mutableStateOf(false) }
    val reduceMotion = store.reduceMotion
    val animatedColour by animateColorAsState(
        avatarColour(colour),
        animationSpec = if (reduceMotion) snap() else tween(220),
        label = "avatarColour"
    )
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = Color(0xFF10141E),
        contentColor = White,
        dragHandle = { BottomSheetDefaults.DragHandle(color = Surface2) }
    ) {
        Column(
            Modifier.fillMaxWidth().padding(bottom = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            YapAvatar(name, size = 88, tint = animatedColour, photo = store.photo, avatarShape = avatarShape)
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
                        .background(Surface2.copy(alpha = 0.55f))
                        .clickable(enabled = !store.photoSaving, role = Role.Button, onClick = onPickPhoto)
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.Center
                ) {
                    if (store.photoSaving) {
                        CircularProgressIndicator(Modifier.size(18.dp), color = Lime, strokeWidth = 2.dp)
                    } else {
                        Icon(Icons.Outlined.PhotoLibrary, null, tint = Lime, modifier = Modifier.size(18.dp))
                    }
                    Spacer(Modifier.width(8.dp))
                    Text(
                        if (store.photo != null) "Change picture" else "Add a picture",
                        style = MaterialTheme.typography.titleSmall,
                        color = White
                    )
                }
                if (store.photo != null) {
                    TextButton(
                        onClick = store::removePhoto,
                        enabled = !store.photoSaving,
                        modifier = Modifier.heightIn(min = 48.dp),
                        colors = ButtonDefaults.textButtonColors(contentColor = Soft)
                    ) { Text("Remove") }
                }
            }
            if (store.photoError.isNotEmpty()) {
                Spacer(Modifier.height(8.dp))
                Text(store.photoError, style = MaterialTheme.typography.bodySmall, color = Coral, modifier = Modifier.padding(horizontal = 24.dp))
            }
            Spacer(Modifier.height(20.dp))
            Text(
                "Choose an avatar",
                style = MaterialTheme.typography.titleMedium,
                color = White,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp)
            )
            Spacer(Modifier.height(12.dp))
            LazyRow(
                contentPadding = PaddingValues(horizontal = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                items(AvatarPickerOrder, key = { it }) { index ->
                    val on = store.photo == null && avatarShape == index
                    val scale by animateFloatAsState(
                        if (on) 1.08f else 1f,
                        animationSpec = if (reduceMotion) snap() else spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium),
                        label = "avatarScale"
                    )
                    Column(
                        Modifier.widthIn(min = 58.dp)
                            .clip(RoundedCornerShape(14.dp))
                            .selectable(on, role = Role.RadioButton) {
                                if (store.photo != null) store.removePhoto()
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
                                .border(if (on) 2.5.dp else 1.dp, if (on) White else Surface2, CircleShape)
                                .padding(if (on) 3.dp else 1.dp),
                            contentAlignment = Alignment.Center
                        ) {
                            YapAvatar(name = name, size = 50, tint = animatedColour, avatarShape = index)
                        }
                        Text(
                            AvatarShapeNames[index],
                            style = MaterialTheme.typography.labelMedium,
                            color = if (on) White else Soft,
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
                        color = Soft,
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
                                        .border(if (on) 3.dp else 0.dp, White, CircleShape),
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
            Button(
                onClick = onDismiss,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp).heightIn(min = 52.dp)
            ) { Text("Done", style = MaterialTheme.typography.titleMedium) }
        }
    }
}

@Composable
internal fun OnboardingScreen(store: ProfileStore, enableNearby: () -> Unit, initialStep: Int = 0) {
    var step by rememberSaveable { mutableIntStateOf(initialStep) }
    var name by rememberSaveable { mutableStateOf(store.name) }
    var colour by rememberSaveable { mutableIntStateOf(store.colour) }
    var avatarShape by rememberSaveable { mutableIntStateOf(store.avatarShape) }
    var showAvatarSheet by rememberSaveable { mutableStateOf(false) }
    val glowColour = if (step == 0 && store.photo == null) avatarColour(colour) else Lime
    val pickPhoto = rememberPickProfilePhoto(store) { showAvatarSheet = false }
    BackHandler(enabled = step > 0) { step -= 1 }
    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(260.dp)
                .background(Brush.verticalGradient(listOf(glowColour.copy(alpha = 0.12f), Color.Transparent)))
        )
        Column(Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 20.dp)) {
            Row(
                Modifier.fillMaxWidth().semantics { contentDescription = "Step ${step + 1} of 2" },
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                repeat(2) { i ->
                    Box(Modifier.height(3.dp).weight(1f).background(if (i <= step) Lime else Surface2, CircleShape))
                }
            }
            Spacer(Modifier.height(24.dp))
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                when (step) {
                    0 -> {
                        // The logo stands in for the word "Yap", so the name is not shown twice.
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text("Welcome to", style = MaterialTheme.typography.headlineLarge.copy(fontSize = 36.sp, lineHeight = 42.sp), color = White)
                            Wordmark(42.dp)
                        }
                        Spacer(Modifier.height(8.dp))
                        Text("Set up your profile to start connecting with your people.", style = MaterialTheme.typography.bodyLarge, color = Soft)
                        Spacer(Modifier.height(32.dp))
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            Box(
                                Modifier.clickable(onClickLabel = "Change avatar", role = Role.Button, onClick = { showAvatarSheet = true }),
                                contentAlignment = Alignment.BottomEnd
                            ) {
                                YapAvatar(name, size = 108, tint = avatarColour(colour), photo = store.photo, avatarShape = avatarShape)
                                Box(
                                    Modifier.size(34.dp).background(Ink, CircleShape).padding(3.dp).background(Lime, CircleShape),
                                    contentAlignment = Alignment.Center
                                ) {
                                    if (store.photoSaving) {
                                        CircularProgressIndicator(Modifier.size(16.dp), color = Ink, strokeWidth = 2.dp)
                                    } else {
                                        Icon(Icons.Outlined.Edit, null, tint = Ink, modifier = Modifier.size(17.dp))
                                    }
                                }
                            }
                        }
                        if (store.photoError.isNotEmpty()) {
                            Spacer(Modifier.height(10.dp))
                            Text(
                                store.photoError,
                                style = MaterialTheme.typography.bodySmall,
                                color = Coral,
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                        Spacer(Modifier.height(28.dp))
                        Text("Your name", style = MaterialTheme.typography.titleMedium, color = White)
                        Spacer(Modifier.height(10.dp))
                        NameField(name, { name = it })
                        Spacer(Modifier.height(8.dp))
                        Text(
                            "Your name and avatar are sent to friends when they scan your pairing code.",
                            style = MaterialTheme.typography.bodySmall,
                            color = Soft
                        )
                        Spacer(Modifier.height(24.dp))
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
                            Icon(Icons.Outlined.Info, null, tint = Soft, modifier = Modifier.padding(top = 2.dp).size(16.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(
                                "Yap is an early, experimental version. Expect rough edges while we build it.",
                                style = MaterialTheme.typography.bodySmall,
                                color = Soft
                            )
                        }
                    }
                    else -> {
                        Row(
                            Modifier.fillMaxWidth().offset(x = (-12).dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            IconButton(onClick = { step = 0 }) {
                                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = White)
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text("Find people nearby", style = MaterialTheme.typography.headlineLarge.copy(fontSize = 36.sp, lineHeight = 42.sp), color = White)
                        Spacer(Modifier.height(8.dp))
                        Text("Yap needs a few permissions to find and talk to phones around you.", style = MaterialTheme.typography.bodyLarge, color = Soft)
                        Spacer(Modifier.height(20.dp))
                        PermissionRow(Icons.Outlined.Bluetooth, "Nearby devices", "Bluetooth and Wi-Fi, to find phones in range")
                        HorizontalDivider(color = Surface2.copy(alpha = 0.65f))
                        PermissionRow(Icons.Outlined.NotificationsNone, "Notifications", "To tell you about new messages")
                        Spacer(Modifier.height(16.dp))
                        Text("You can change this any time in Settings → Network & connections.", style = MaterialTheme.typography.bodySmall, color = Soft)
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
            when (step) {
                0 -> ArrowButton("Continue", { step = 1 }, enabled = name.isNotBlank())
                else -> {
                    ArrowButton("Turn on mesh", { store.finishOnboarding(name, colour, avatarShape); enableNearby() }, icon = Icons.Default.Hub)
                    TextButton(
                        onClick = { store.finishOnboarding(name, colour, avatarShape) },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                        colors = ButtonDefaults.textButtonColors(contentColor = Soft)
                    ) { Text("Not now") }
                }
            }
        }
    }
    if (showAvatarSheet) {
        AvatarPickerSheet(
            store = store,
            name = name,
            colour = colour,
            avatarShape = avatarShape,
            onSelectShape = { avatarShape = it },
            onSelectColour = { colour = it },
            onPickPhoto = pickPhoto,
            onDismiss = { showAvatarSheet = false }
        )
    }
}

@Composable
internal fun ProfileScreen(store: ProfileStore, fingerprint: String, addFriend: () -> Unit, openSettings: () -> Unit, back: () -> Unit) {
    var editingName by rememberSaveable { mutableStateOf(false) }
    var draftName by rememberSaveable { mutableStateOf(store.name) }
    var showAvatarSheet by rememberSaveable { mutableStateOf(false) }
    var details by rememberSaveable { mutableStateOf(false) }
    val pickPhoto = rememberPickProfilePhoto(store) { showAvatarSheet = false }
    val glowColour = if (store.photo == null) avatarColour(store.colour) else Lime
    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(240.dp)
                .background(Brush.verticalGradient(listOf(glowColour.copy(alpha = 0.10f), Color.Transparent)))
        )
        Column(Modifier.fillMaxSize()) {
            PageHeader("Your profile", back)
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp)) {
                Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(
                        Modifier.clickable(onClickLabel = "Change avatar", role = Role.Button, onClick = { showAvatarSheet = true }),
                        contentAlignment = Alignment.BottomEnd
                    ) {
                        YapAvatar(store.name, size = 128, tint = avatarColour(store.colour), photo = store.photo, avatarShape = store.avatarShape)
                        Box(
                            Modifier.size(38.dp).background(Ink, CircleShape).padding(3.dp).background(Lime, CircleShape),
                            contentAlignment = Alignment.Center
                        ) {
                            if (store.photoSaving) {
                                CircularProgressIndicator(Modifier.size(16.dp), color = Ink, strokeWidth = 2.dp)
                            } else {
                                Icon(Icons.Outlined.Edit, null, tint = Ink, modifier = Modifier.size(18.dp))
                            }
                        }
                    }
                    Spacer(Modifier.height(14.dp))
                    Text(
                        store.name.ifEmpty { "No name set" },
                        style = MaterialTheme.typography.headlineMedium,
                        color = if (store.name.isEmpty()) Soft else White
                    )
                    if (store.photoError.isNotEmpty()) {
                        Spacer(Modifier.height(6.dp))
                        Text(store.photoError, style = MaterialTheme.typography.bodySmall, color = Coral)
                    }
                }
                Spacer(Modifier.height(16.dp))
                LimeAction("Add a friend", "Show your code, scan theirs", Icons.Default.QrCode2, addFriend)
                Spacer(Modifier.height(16.dp))
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 56.dp)
                        .clickable(role = Role.Button, onClick = { draftName = store.name; editingName = true })
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.Person, null, tint = Soft, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Display name", style = MaterialTheme.typography.bodySmall, color = Soft)
                        Text(
                            store.name.ifEmpty { "Set your name" },
                            style = MaterialTheme.typography.titleMedium,
                            color = if (store.name.isEmpty()) Lime else White
                        )
                    }
                    Icon(Icons.Outlined.Edit, null, tint = Soft, modifier = Modifier.size(20.dp))
                }
                HorizontalDivider(color = Surface2.copy(alpha = 0.6f))
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 56.dp)
                        .clickable(role = Role.Button, onClick = openSettings)
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.Settings, null, tint = Soft, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Settings", style = MaterialTheme.typography.titleMedium, color = White)
                        Text("Connections, privacy, notifications and more", style = MaterialTheme.typography.bodySmall, color = Soft)
                    }
                    Icon(Icons.Default.ChevronRight, null, tint = Soft, modifier = Modifier.size(20.dp))
                }
                HorizontalDivider(color = Surface2.copy(alpha = 0.6f))
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 56.dp)
                        .clickable(role = Role.Button, onClick = { details = !details })
                        .padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.Fingerprint, null, tint = Soft, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Advanced details", style = MaterialTheme.typography.titleMedium, color = White)
                        Text("Your fingerprint", style = MaterialTheme.typography.bodySmall, color = Soft)
                    }
                    Icon(if (details) Icons.Default.ExpandLess else Icons.Default.ExpandMore, null, tint = Soft, modifier = Modifier.size(20.dp))
                }
                if (details) {
                    Column(Modifier.padding(start = 38.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        SelectionContainer {
                            Text(fingerprint.ifEmpty { "Not available yet" }.chunked(8).joinToString(" "), color = White, style = MaterialTheme.typography.bodyMedium)
                        }
                        Text("A friend can compare this with what their phone shows to confirm it is really you.", style = MaterialTheme.typography.bodySmall, color = Soft)
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (showAvatarSheet) {
        AvatarPickerSheet(
            store = store,
            name = store.name,
            colour = store.colour,
            avatarShape = store.avatarShape,
            onSelectShape = { store.save(store.name, store.colour, it) },
            onSelectColour = { store.save(store.name, it, store.avatarShape) },
            onPickPhoto = pickPhoto,
            onDismiss = { showAvatarSheet = false }
        )
    }
    if (editingName) {
        val trimmed = draftName.trim()
        val canSave = trimmed.isNotEmpty() && trimmed != store.name
        AlertDialog(
            onDismissRequest = { editingName = false },
            containerColor = Surface,
            titleContentColor = White,
            textContentColor = Soft,
            title = { Text(if (store.name.isEmpty()) "Set your name" else "Change your name") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        "Existing contacts keep the name they saved unless you pair again.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = Soft
                    )
                    NameField(draftName, { draftName = it })
                    Text(
                        "${trimmed.length} / $MaxProfileName",
                        style = MaterialTheme.typography.bodySmall,
                        color = Soft,
                        modifier = Modifier.align(Alignment.End)
                    )
                }
            },
            confirmButton = {
                TextButton(
                    onClick = { store.save(trimmed, store.colour); editingName = false },
                    enabled = canSave
                ) { Text("Save name") }
            },
            dismissButton = {
                TextButton(
                    onClick = { editingName = false },
                    colors = ButtonDefaults.textButtonColors(contentColor = Soft)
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
        OnboardingScreen(
            store = ProfileStore(androidx.compose.ui.platform.LocalContext.current),
            enableNearby = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun OnboardingStep2Preview() {
    YapTheme {
        OnboardingScreen(
            store = ProfileStore(androidx.compose.ui.platform.LocalContext.current),
            enableNearby = {},
            initialStep = 1
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ProfileScreenPreview() {
    YapTheme {
        ProfileScreen(
            store = ProfileStore(androidx.compose.ui.platform.LocalContext.current),
            fingerprint = "A1B2C3D4E5F67890",
            addFriend = {},
            openSettings = {},
            back = {}
        )
    }
}
