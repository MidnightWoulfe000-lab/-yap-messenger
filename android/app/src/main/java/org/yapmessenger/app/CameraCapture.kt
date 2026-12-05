package org.yapmessenger.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File

/*
 * The camera button uses the phone's own camera app (the system's TakePicture), writing to a file in the app's private cache through
 * SharedFileProvider. Nothing is kept: the file is deleted when the photo is sent or thrown away, and when the chat is left.
 */

/** A new, empty file in the shared cache folder for the camera to write to, and the address the camera app is given for it. */
internal fun newCaptureFile(context: Context): Pair<File, Uri> {
    val folder = File(context.cacheDir, SharedCacheFolder).apply { mkdirs() }
    val file = File(folder, "camera-${System.currentTimeMillis()}.jpg")
    return file to FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)
}

/** A shrunk copy of the photo to show on screen (at most about 1,400 pixels on the long side). */
internal fun previewBitmap(file: File): Bitmap? = try {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.absolutePath, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 1400) sample *= 2
    BitmapFactory.decodeFile(file.absolutePath, BitmapFactory.Options().apply { inSampleSize = sample })
} catch (_: Throwable) { null }

/**
 * The photo just taken, full screen, with a caption field and a send button. Nothing is sent until the send button is pressed.
 * It is drawn inside the chat screen, not in a separate window, so the system bars and keyboard are handled by the same insets as the
 * rest of the app. The layout is a column (buttons, photo, caption bar), so a tall or wide photo can never push the bar off the screen.
 */
@Composable
internal fun CapturePreview(photo: File, onSend: (String) -> Unit, onRetake: () -> Unit, onCancel: () -> Unit) {
    var bitmap by remember(photo) { mutableStateOf<Bitmap?>(null) }
    var caption by remember { mutableStateOf("") }
    LaunchedEffect(photo) { bitmap = withContext(Dispatchers.IO) { previewBitmap(photo) } }
    BackHandler(onBack = onCancel)
    Column(
        Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().imePadding()
            .semantics { contentDescription = "Photo preview" }
    ) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onCancel, Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Discard the photo", tint = Color.White) }
            Spacer(Modifier.weight(1f))
            TextButton(onClick = onRetake, Modifier.heightIn(min = 48.dp)) { Text("Retake", color = Color.White) }
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            bitmap?.let { Image(it.asImageBitmap(), "The photo you took", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
                ?: Text("Opening the photo…", color = Color.White)
        }
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Row(
                Modifier.weight(1f).clip(YapShapes.Large).background(Color.White.copy(alpha = 0.14f)).padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(Modifier.weight(1f)) {
                    if (caption.isEmpty()) Text("Add a caption…", color = Color.White.copy(alpha = 0.65f), style = MaterialTheme.typography.bodyLarge)
                    BasicTextField(
                        caption, { caption = it.take(500) }, maxLines = 3,
                        textStyle = MaterialTheme.typography.bodyLarge.copy(color = Color.White), cursorBrush = SolidColor(Lime),
                        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Caption" }
                    )
                }
            }
            FilledIconButton(
                onClick = { onSend(caption.trim()) }, enabled = bitmap != null, modifier = Modifier.size(48.dp), shape = CircleShape,
                colors = IconButtonDefaults.filledIconButtonColors(containerColor = Lime, contentColor = Ink, disabledContainerColor = Color.White.copy(alpha = 0.2f))
            ) { Icon(Icons.AutoMirrored.Filled.Send, "Send photo", Modifier.size(22.dp)) }
        }
    }
}
