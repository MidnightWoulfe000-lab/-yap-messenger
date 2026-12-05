package org.yapmessenger.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.Image
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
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
    // Measured from the activity: a dialog window reports no bar sizes of its own (see rememberDialogBarCover).
    val activityView = LocalView.current.rootView
    val motion = yapMotionAllowed()
    val visible = remember { MutableTransitionState(!motion).apply { targetState = true } }
    val scope = rememberCoroutineScope()
    // Closing fades the photo out first, then tells the caller (which removes the dialog).
    fun finish() {
        if (!motion) { close(); return }
        if (!visible.targetState) return
        visible.targetState = false
        scope.launch {
            snapshotFlow { visible.currentState }.first { !it }
            close()
        }
    }
    Dialog(onDismissRequest = ::finish, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val (measure, covered) = rememberDialogBarCover(activityView)
        AnimatedVisibility(
            visibleState = visible,
            enter = YapMotion.enterOr(motion) { YapMotion.scrimIn() },
            exit = YapMotion.exitOr(motion) { YapMotion.scrimOut() }
        ) {
            PhotoViewerContent(image, ::finish, measure, statusBar = covered.first)
        }
    }
}

@Composable
internal fun PhotoViewerContent(image: ImageBitmap, close: () -> Unit, modifier: Modifier = Modifier, statusBar: Dp = 0.dp) {
    var zoom by remember { mutableFloatStateOf(PHOTO_MIN_ZOOM) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    Box(modifier.fillMaxSize().background(Color.Black).testTag("photo-viewer")) {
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
        // Where the dialog window starts under the status bar, the close button is pushed down by the measured amount.
        IconButton(onClick = close, modifier = Modifier.align(Alignment.TopStart).padding(top = statusBar).padding(12.dp)) {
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
