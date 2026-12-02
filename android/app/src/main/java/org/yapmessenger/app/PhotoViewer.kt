package org.yapmessenger.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.graphics.createBitmap

/** Smallest and largest zoom of the full-screen photo. */
internal const val PHOTO_MIN_ZOOM = 1f
internal const val PHOTO_MAX_ZOOM = 6f

/**
 * A photo already on this phone, full screen on black: fit to the screen, pinch to zoom, drag to pan.
 * Back or the close button returns to the chat. Nothing is stored or sent.
 */
@Composable
internal fun PhotoViewer(image: ImageBitmap, close: () -> Unit) {
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        PhotoViewerContent(image, close)
    }
}

@Composable
internal fun PhotoViewerContent(image: ImageBitmap, close: () -> Unit) {
    var zoom by remember { mutableFloatStateOf(PHOTO_MIN_ZOOM) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    Box(Modifier.fillMaxSize().background(Color.Black).testTag("photo-viewer")) {
        Image(
            image, "Photo, full screen",
            Modifier.fillMaxSize()
                .pointerInput(Unit) {
                    detectTransformGestures { _, move, gesture, _ ->
                        zoom = (zoom * gesture).coerceIn(PHOTO_MIN_ZOOM, PHOTO_MAX_ZOOM)
                        pan = if (zoom <= PHOTO_MIN_ZOOM) Offset.Zero else pan + move
                    }
                }
                .graphicsLayer { scaleX = zoom; scaleY = zoom; translationX = pan.x; translationY = pan.y },
            contentScale = ContentScale.Fit
        )
        IconButton(onClick = close, modifier = Modifier.align(Alignment.TopStart).padding(12.dp)) {
            Icon(Icons.Default.Close, "Close photo", tint = Color.White)
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF000000)
@Composable
fun PhotoViewerPreview() {
    val bmp = remember {
        createBitmap(480, 320).apply {
            val canvas = android.graphics.Canvas(this)
            canvas.drawColor(android.graphics.Color.rgb(25, 30, 43))
            val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
            paint.color = android.graphics.Color.rgb(199, 255, 60)
            canvas.drawCircle(240f, 160f, 80f, paint)
        }.asImageBitmap()
    }
    YapTheme {
        PhotoViewerContent(image = bmp, close = {})
    }
}
