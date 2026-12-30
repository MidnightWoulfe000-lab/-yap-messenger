package org.yapmessenger.app

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.SurfaceTexture
import android.os.SystemClock
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Yap's own camera for Flare: a photo button, and a clip button where the phone has a hardware H.264 or HEVC encoder. There is no
 * gallery here. What it takes is handed back as a [FlareDraft], stamped with the moment it was taken.
 */
@Composable
internal fun FlareCaptureScreen(video: ClipVideo?, onTaken: (FlareDraft) -> Unit, onCancel: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var granted by remember { mutableStateOf(context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    var error by remember { mutableStateOf("") }
    var ready by remember { mutableStateOf(false) }
    var aspect by remember { mutableStateOf(3f / 4f) }
    var clipMode by remember { mutableStateOf(false) }
    var recording by remember { mutableStateOf(false) }
    var taking by remember { mutableStateOf(false) }
    var seconds by remember { mutableIntStateOf(0) }
    var camera by remember { mutableStateOf<FlareCamera?>(null) }
    var texture by remember { mutableStateOf<TextureView?>(null) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted = it; if (!it) error = "Allow the camera to take a flare." }
    val microphone = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { startClip(context, camera, it, { recording = true; seconds = 0 }, { error = it }, scope, onTaken, { recording = false }) }
    LaunchedEffect(Unit) { if (!granted) permission.launch(Manifest.permission.CAMERA) }
    // Leaving while recording throws the unfinished master away.
    val abandon = { if (recording) { camera?.stopClip(); recording = false; lastClip?.delete() }; onCancel() }
    BackHandler { abandon() }

    // Opens the camera once the preview surface and the permission are both there.
    LaunchedEffect(granted, texture) {
        val view = texture ?: return@LaunchedEffect
        if (!granted || camera != null || view.surfaceTexture == null) return@LaunchedEffect
        val cam = FlareCamera(context, view, video) { error = it }
        camera = cam
        cam.setClipMode(clipMode) {}
        cam.open { aspect = cam.size.height.toFloat() / cam.size.width; ready = true }
    }
    LaunchedEffect(clipMode) { camera?.let { cam -> cam.setClipMode(clipMode) { aspect = cam.size.height.toFloat() / cam.size.width } } }
    DisposableEffect(Unit) { onDispose { camera?.close(); camera = null } }
    LaunchedEffect(recording) { while (recording) { delay(1000); seconds++ } }

    Column(Modifier.fillMaxSize().background(Color.Black).statusBarsPadding().navigationBarsPadding().testTag("flare-capture")) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = abandon, Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Close the camera", tint = Color.White) }
            if (recording) Text("Recording ${seconds}s of ${FlareRules.CLIP_MAX_SECONDS}s", color = Coral, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = 8.dp))
        }
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            if (granted) {
                AndroidView(
                    factory = { ctx ->
                        TextureView(ctx).apply {
                            surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                                override fun onSurfaceTextureAvailable(s: SurfaceTexture, w: Int, h: Int) { texture = this@apply }
                                override fun onSurfaceTextureSizeChanged(s: SurfaceTexture, w: Int, h: Int) {}
                                override fun onSurfaceTextureDestroyed(s: SurfaceTexture) = true
                                override fun onSurfaceTextureUpdated(s: SurfaceTexture) {}
                            }
                        }
                    },
                    modifier = Modifier.aspectRatio(aspect, matchHeightConstraintsFirst = false)
                )
            }
            if (error.isNotEmpty()) Text(error, color = Color.White, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(24.dp).testTag("flare-capture-error"))
        }
        Column(Modifier.fillMaxWidth().padding(bottom = 18.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            if (video != null) Row(Modifier.padding(bottom = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ModeChip("Photo", !clipMode && !recording) { if (!recording) clipMode = false }
                ModeChip("Clip, up to ${FlareRules.CLIP_MAX_SECONDS} seconds", clipMode) { if (!recording) clipMode = true }
            } else Text("This phone can post photos only.", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(bottom = 10.dp))
            Box(
                Modifier.size(76.dp).clip(CircleShape).border(4.dp, Color.White, CircleShape).padding(7.dp).clip(CircleShape)
                    .background(if (recording) Coral else if (taking) Color.White.copy(alpha = 0.4f) else Lime)
                    .clickable(enabled = ready && !taking, role = Role.Button, onClickLabel = if (clipMode) (if (recording) "Stop the clip" else "Start the clip") else "Take a photo") {
                        val cam = camera ?: return@clickable
                        if (!clipMode) {
                            taking = true
                            cam.takePhoto(FlareCamera.displayRotation(context)) { shot ->
                                if (shot == null) { taking = false; error = "The camera isn't ready yet." }
                                else scope.launch {
                                    val file = withContext(Dispatchers.IO) { runCatching { FlareFiles.newFile(context, "jpg").also { it.writeBytes(shot.first) } }.getOrNull() }
                                    taking = false
                                    if (file != null) onTaken(FlareDraft.fromCamera(FlareKind.Photo, file, shot.second)) else error = FlareOutgoing.NO_SPACE
                                }
                            }
                        } else if (recording) {
                            val at = cam.stopClip()
                            recording = false
                            if (at != null) onTaken(FlareDraft.fromCamera(FlareKind.Clip, lastClip ?: return@clickable, at)) else { lastClip?.delete(); error = "That clip didn't record." }
                        } else if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                            startClip(context, cam, true, { recording = true; seconds = 0 }, { error = it }, scope, onTaken, { recording = false })
                        } else microphone.launch(Manifest.permission.RECORD_AUDIO)
                    }
                    .testTag("flare-shutter")
                    .semantics { contentDescription = if (clipMode) (if (recording) "Stop the clip" else "Start the clip") else "Take a photo" }
            )
        }
    }
}

/** The file the clip in progress is writing to. */
private var lastClip: java.io.File? = null

private fun startClip(
    context: android.content.Context, camera: FlareCamera?, audio: Boolean, started: () -> Unit, fail: (String) -> Unit,
    scope: kotlinx.coroutines.CoroutineScope, onTaken: (FlareDraft) -> Unit, stopped: () -> Unit
) {
    val cam = camera ?: return
    val file = FlareFiles.newFile(context, "mp4")
    lastClip = file
    started()
    cam.startClip(file, audio, FlareCamera.displayRotation(context)) {
        // The 15-second limit was reached: the recorder stops itself, so the clip is finished here.
        scope.launch(Dispatchers.Main) {
            val at = cam.stopClip()
            stopped()
            if (at != null) onTaken(FlareDraft.fromCamera(FlareKind.Clip, file, at)) else { file.delete(); fail("That clip didn't record.") }
        }
    }
}

@Composable
private fun ModeChip(label: String, selected: Boolean, onClick: () -> Unit) {
    Text(
        label, color = if (selected) Ink else Color.White, style = MaterialTheme.typography.labelLarge,
        modifier = Modifier.heightIn(min = 48.dp).clip(YapShapes.Small).background(if (selected) Lime else Color.White.copy(alpha = 0.14f))
            .clickable(role = Role.Tab, onClick = onClick).padding(horizontal = 16.dp, vertical = 14.dp)
    )
}
