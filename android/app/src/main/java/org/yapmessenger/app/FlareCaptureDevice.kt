package org.yapmessenger.app

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Matrix
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.net.Uri
import android.provider.Settings
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** What the camera screen needs of a camera, so that tests can stand one in. */
internal interface FlareCaptureDevice {
    /** The preview is up and a picture can be taken. */
    val ready: Boolean
    /** Width over height of what the preview shows, which is also the shape of what is saved: 9:16, or 16:9 held sideways. */
    val aspect: Float
    /** There is a camera on each side of the phone. */
    val canSwitch: Boolean
    /** What is wrong with the camera, in words for the person, or empty. */
    val problem: String
    /** Lets go of the camera while Yap is out of sight, as Android would take it anyway. */
    fun stop()
    /** Opens it again. Also used before the preview exists, when it does nothing. */
    fun start()
    /** Tries again after [problem]. */
    fun retry()
    @Composable fun Preview(modifier: Modifier)
    fun switch()
    fun takePhoto(done: (FlareDraft?, String?) -> Unit)
    /** [started] comes once frames are being recorded, [limit] if the recorder stops by itself. */
    fun startClip(withAudio: Boolean, started: () -> Unit, limit: () -> Unit, failed: (String) -> Unit)
    /** Stops and keeps the clip; null when nothing usable was recorded, and then nothing is left behind. */
    fun stopClip(): FlareDraft?
    /** Stops, if recording, and deletes what was written. */
    fun dropClip()
    fun close()
}

internal interface FlareCapturePermissions {
    val camera: Boolean
    /** Android will no longer ask for the camera, so only the app's settings can allow it. */
    val cameraNeedsSettings: Boolean
    fun requestCamera()
    fun openSettings()
    val microphone: Boolean
    /** The person has not been asked about the microphone yet. */
    val microphoneUndecided: Boolean
    fun requestMicrophone()
    /** Looks again, after coming back from the settings. */
    fun refresh()
}

private fun Context.activity(): Activity? = generateSequence(this) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()

@Composable
internal fun rememberCapturePermissions(): FlareCapturePermissions {
    val context = LocalContext.current
    fun has(permission: String) = context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    var camera by remember { mutableStateOf(has(Manifest.permission.CAMERA)) }
    var needsSettings by remember { mutableStateOf(false) }
    var microphoneAsked by remember { mutableStateOf(FlarePrefs.microphoneAsked(context)) }
    val cameraAsk = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        camera = granted
        needsSettings = !granted && context.activity()?.shouldShowRequestPermissionRationale(Manifest.permission.CAMERA) == false
    }
    val microphoneAsk = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { FlarePrefs.setMicrophoneAsked(context); microphoneAsked = true }
    return remember {
        object : FlareCapturePermissions {
            override val camera get() = camera
            override val cameraNeedsSettings get() = needsSettings
            override fun requestCamera() = cameraAsk.launch(Manifest.permission.CAMERA)
            override fun openSettings() {
                runCatching { context.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))) }
            }
            override val microphone get() = has(Manifest.permission.RECORD_AUDIO)
            override val microphoneUndecided get() = !microphone && !microphoneAsked
            override fun requestMicrophone() = microphoneAsk.launch(Manifest.permission.RECORD_AUDIO)
            override fun refresh() { camera = has(Manifest.permission.CAMERA) }
        }
    }
}

/** Yap's own camera ([FlareCamera]) with its preview and the files it writes. */
private class CameraDeviceForFlare(private val context: Context, private val video: ClipVideo?, private val scope: CoroutineScope) : FlareCaptureDevice {
    override var ready by mutableStateOf(false); private set
    override var aspect by mutableFloatStateOf(if (FlareCamera.displayRotation(context) % 2 == 1) 16f / 9f else 9f / 16f); private set
    /** The shape of the camera's whole picture as it stands on the screen; the preview shows its middle. */
    private var whole by mutableFloatStateOf(aspect)
    override val canSwitch = FlareCamera.hasBothSides(context)
    private var front by mutableStateOf(false)
    private var camera: FlareCamera? = null
    /** The file the clip in progress is writing to. */
    private var clip: File? = null
    private var failed: ((String) -> Unit)? = null
    override var problem by mutableStateOf(""); private set
    private var view: TextureView? = null
    private var stopped = false

    /** A camera that has been replaced or closed is not listened to: its answers are about something that has gone. */
    private fun open(texture: TextureView) {
        problem = ""; ready = false
        lateinit var made: FlareCamera
        made = FlareCamera(texture.context, texture, video, { message -> texture.post { if (camera === made) trouble(message) } }, front)
        camera = made
        made.open { if (camera === made) { turn(texture, texture.width, texture.height); shape(); ready = true } }
        shape()
    }

    private fun trouble(message: String) {
        val clipFailed = failed
        // A clip that could not be made leaves a working camera; anything else leaves none until it is opened again.
        if (clipFailed == null || camera?.alive != true) { ready = false; problem = message }
        clipFailed?.invoke(message)
    }

    private fun release() { dropClip(); camera?.close(); camera = null; ready = false; problem = "" }

    override fun stop() { stopped = true; release() }

    override fun start() {
        stopped = false
        // The preview's surface may have lived through it, and then nothing else would say to open the camera.
        val texture = view ?: return
        if (camera == null && texture.isAvailable) open(texture)
    }

    override fun retry() { release(); start() }

    private fun shape() {
        val cam = camera ?: return
        val turned = cam.quarterTurned(FlareCamera.displayRotation(context))
        whole = if (turned) cam.size.height.toFloat() / cam.size.width else cam.size.width.toFloat() / cam.size.height
        aspect = if (whole > 1) 16f / 9f else 9f / 16f
    }

    @Composable
    override fun Preview(modifier: Modifier) {
        key(front) {
            // The view has the camera's own shape, so nothing is stretched, and what hangs over [modifier]'s shape is clipped away.
            FlareCover(whole, modifier) { sized -> AndroidView(
                factory = { ctx ->
                    TextureView(ctx).apply {
                        surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                            override fun onSurfaceTextureAvailable(s: SurfaceTexture, w: Int, h: Int) {
                                view = this@apply
                                if (!stopped) { camera?.close(); open(this@apply) }
                            }
                            override fun onSurfaceTextureSizeChanged(s: SurfaceTexture, w: Int, h: Int) {
                                // A TextureView asks for buffers of its own size when it changes; the camera's size is the one wanted.
                                camera?.size?.let { s.setDefaultBufferSize(it.width, it.height) }
                                turn(this@apply, w, h)
                            }
                            override fun onSurfaceTextureDestroyed(s: SurfaceTexture): Boolean {
                                if (view === this@apply) { release(); view = null }
                                return true
                            }
                            override fun onSurfaceTextureUpdated(s: SurfaceTexture) {}
                        }
                    }
                },
                modifier = sized
            ) }
        }
    }

    /** With the phone on its side the preview's buffers have to be turned to match the screen. */
    private fun turn(view: TextureView, width: Int, height: Int) {
        val size = camera?.size ?: return
        val rotation = FlareCamera.displayRotation(context)
        val matrix = Matrix()
        if (rotation == android.view.Surface.ROTATION_90 || rotation == android.view.Surface.ROTATION_270) {
            val seen = RectF(0f, 0f, width.toFloat(), height.toFloat())
            val buffer = RectF(0f, 0f, size.height.toFloat(), size.width.toFloat()).apply { offset(seen.centerX() - centerX(), seen.centerY() - centerY()) }
            matrix.setRectToRect(seen, buffer, Matrix.ScaleToFit.FILL)
            val scale = maxOf(height.toFloat() / size.height, width.toFloat() / size.width)
            matrix.postScale(scale, scale, seen.centerX(), seen.centerY())
            matrix.postRotate(90f * (rotation - 2), seen.centerX(), seen.centerY())
        }
        view.setTransform(matrix)
    }

    override fun switch() { release(); view = null; front = !front }

    override fun takePhoto(done: (FlareDraft?, String?) -> Unit) {
        val cam = camera ?: return done(null, "The camera isn't ready yet.")
        cam.takePhoto(FlareCamera.displayRotation(context)) { shot ->
            if (shot == null) done(null, "The camera isn't ready yet.")
            else scope.launch {
                val file = withContext(Dispatchers.IO) { runCatching { FlareFiles.newFile(context, "jpg").also { it.writeBytes(shot.first) } }.getOrNull() }
                if (file != null) done(FlareDraft.fromCamera(FlareKind.Photo, file, shot.second), null) else done(null, FlareOutgoing.NO_SPACE)
            }
        }
    }

    override fun startClip(withAudio: Boolean, started: () -> Unit, limit: () -> Unit, failed: (String) -> Unit) {
        val cam = camera ?: return failed("The camera isn't ready yet.")
        val file = FlareFiles.newFile(context, "mp4")
        clip = file
        this.failed = { message -> dropClip(); failed(message) }
        cam.startClip(file, withAudio, FlareCamera.displayRotation(context), { if (clip === file) { shape(); started() } }) { scope.launch(Dispatchers.Main) { if (clip === file) limit() } }
        shape()
    }

    override fun stopClip(): FlareDraft? {
        val file = clip ?: return null
        clip = null; failed = null
        val at = camera?.stopClip()
        shape()
        if (at == null) { file.delete(); return null }
        return FlareDraft.fromCamera(FlareKind.Clip, file, at)
    }

    override fun dropClip() {
        val file = clip ?: return
        clip = null; failed = null
        camera?.stopClip()
        shape()
        file.delete()
    }

    override fun close() { release(); view = null }
}

@Composable
internal fun rememberFlareCamera(video: ClipVideo?): FlareCaptureDevice {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return remember { CameraDeviceForFlare(context, video, scope) }
}

/** [content] given the size that covers this space in the shape [aspect], centred, with what hangs over clipped. */
@Composable
internal fun FlareCover(aspect: Float, modifier: Modifier, content: @Composable (Modifier) -> Unit) {
    BoxWithConstraints(modifier.clipToBounds(), contentAlignment = Alignment.Center) {
        val (width, height) = FlareImage.cover(maxWidth.value, maxHeight.value, aspect)
        content(Modifier.requiredSize(width.dp, height.dp))
    }
}
