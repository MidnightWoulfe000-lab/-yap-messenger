package org.yapmessenger.app

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.MediaRecorder
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.util.Size
import android.view.Surface
import android.view.TextureView
import android.view.WindowManager
import java.io.File

/*
 * Yap's own camera for Flare, built on Android's Camera2 and MediaRecorder (the platform's own classes; CameraX is not a dependency).
 * A photo is a frame of the live preview, so it carries no metadata to begin with, and is still re-encoded by FlareImage. A clip is
 * recorded straight to a 480p, 15 frames a second, 100 kbit/s MP4 by the phone's hardware encoder. No location is ever set on it.
 * Every picture is stamped with the phone's monotonic clock the moment it is taken (FlareDraft).
 */
internal class FlareCamera(private val context: Context, private val texture: TextureView, private val video: ClipVideo?, private val onError: (String) -> Unit) {
    private val manager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
    private val thread = HandlerThread("flare-camera").apply { start() }
    private val handler = Handler(thread.looper)
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var recorder: MediaRecorder? = null
    private var cameraId: String? = null
    private var sensorOrientation = 90
    /** The size the preview and the clip use: close to 480p. */
    var size: Size = Size(640, 480); private set
    private var closed = false

    @SuppressLint("MissingPermission")
    fun open(onReady: () -> Unit) {
        if (context.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) { onError("Allow the camera to take a flare."); return }
        val id = manager.cameraIdList.firstOrNull {
            manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
        } ?: manager.cameraIdList.firstOrNull()
        if (id == null) { onError("This phone has no camera Yap can use."); return }
        cameraId = id
        val characteristics = manager.getCameraCharacteristics(id)
        sensorOrientation = characteristics.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
        val map = characteristics.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
        val previewSizes = map?.getOutputSizes(SurfaceTexture::class.java).orEmpty().toSet()
        val recordSizes = map?.getOutputSizes(MediaRecorder::class.java).orEmpty().toSet()
        size = chooseSize(if (video != null) previewSizes.intersect(recordSizes) else previewSizes)
        try {
            manager.openCamera(id, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) { if (closed) camera.close() else { device = camera; startPreview(onReady) } }
                override fun onDisconnected(camera: CameraDevice) { camera.close(); device = null }
                override fun onError(camera: CameraDevice, error: Int) { camera.close(); device = null; this@FlareCamera.onError("The camera could not start.") }
            }, handler)
        } catch (_: CameraAccessException) { onError("The camera could not start.") } catch (_: SecurityException) { onError("Allow the camera to take a flare.") }
    }

    private fun startPreview(onReady: () -> Unit) {
        val camera = device ?: return
        val surfaceTexture = texture.surfaceTexture ?: return
        surfaceTexture.setDefaultBufferSize(size.width, size.height)
        val surface = Surface(surfaceTexture)
        try {
            val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply { addTarget(surface) }
            @Suppress("DEPRECATION")
            camera.createCaptureSession(listOf(surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(s: CameraCaptureSession) {
                    if (closed) { s.close(); return }
                    session = s
                    request.set(CaptureRequest.CONTROL_MODE, CaptureRequest.CONTROL_MODE_AUTO)
                    runCatching { s.setRepeatingRequest(request.build(), null, handler) }
                    texture.post(onReady)
                }
                override fun onConfigureFailed(s: CameraCaptureSession) { onError("The camera could not start.") }
            }, handler)
        } catch (_: Exception) { onError("The camera could not start.") }
    }

    /** A frame of the preview, stamped now. The caller turns it into a clean WebP. */
    fun photo(): Pair<android.graphics.Bitmap, Long>? {
        val bitmap = texture.bitmap ?: return null
        return bitmap to SystemClock.elapsedRealtime()
    }

    /** Starts recording to [file]. Sound is recorded only when [withAudio] (the person allowed the microphone). */
    fun startClip(file: File, withAudio: Boolean, rotation: Int, onStopped: () -> Unit) {
        val camera = device ?: return
        val codec = video ?: return
        val surfaceTexture = texture.surfaceTexture ?: return
        try {
            session?.close(); session = null
            @Suppress("DEPRECATION")
            val r = MediaRecorder().also { recorder = it }
            if (withAudio) r.setAudioSource(MediaRecorder.AudioSource.MIC)
            r.setVideoSource(MediaRecorder.VideoSource.SURFACE)
            r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            r.setOutputFile(file.absolutePath)
            r.setVideoEncodingBitRate(VIDEO_BITRATE)
            r.setVideoFrameRate(FRAME_RATE)
            r.setVideoSize(size.width, size.height)
            r.setVideoEncoder(if (codec == ClipVideo.Hevc) MediaRecorder.VideoEncoder.HEVC else MediaRecorder.VideoEncoder.H264)
            if (withAudio) { r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC); r.setAudioEncodingBitRate(AUDIO_BITRATE); r.setAudioSamplingRate(AUDIO_RATE) }
            r.setMaxDuration(FlareRules.CLIP_MAX_SECONDS * 1000)
            r.setOrientationHint(((sensorOrientation - rotation * 90) + 360) % 360)
            r.setOnInfoListener { _, what, _ -> if (what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) onStopped() }
            r.prepare()
            surfaceTexture.setDefaultBufferSize(size.width, size.height)
            val preview = Surface(surfaceTexture)
            val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply { addTarget(preview); addTarget(r.surface) }
            request.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, android.util.Range(FRAME_RATE, FRAME_RATE))
            @Suppress("DEPRECATION")
            camera.createCaptureSession(listOf(preview, r.surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(s: CameraCaptureSession) {
                    session = s
                    runCatching { s.setRepeatingRequest(request.build(), null, handler); r.start() }.onFailure { onError("The clip could not start.") }
                }
                override fun onConfigureFailed(s: CameraCaptureSession) { onError("The clip could not start.") }
            }, handler)
        } catch (_: Exception) { releaseRecorder(); onError("The clip could not start.") }
    }

    /** Stops recording. Returns the moment it stopped (the clip counts as taken then) or null when nothing usable was recorded. */
    fun stopClip(): Long? {
        val r = recorder ?: return null
        recorder = null
        val ok = runCatching { r.stop() }.isSuccess
        val at = SystemClock.elapsedRealtime()
        runCatching { r.reset(); r.release() }
        runCatching { session?.close() }; session = null
        if (!closed && device != null) startPreview {}
        return if (ok) at else null
    }

    private fun releaseRecorder() { runCatching { recorder?.release() }; recorder = null }

    fun close() {
        closed = true
        releaseRecorder()
        runCatching { session?.close() }; session = null
        runCatching { device?.close() }; device = null
        thread.quitSafely()
    }

    companion object {
        const val VIDEO_BITRATE = 100_000
        const val AUDIO_BITRATE = 24_000
        const val AUDIO_RATE = 16_000
        const val FRAME_RATE = 15

        /** The size closest to 480p (height 480, up to 854 wide), preferring 16:9 then 4:3. */
        fun chooseSize(options: Collection<Size>): Size {
            val usable = options.filter { it.height <= 480 && it.width <= 854 && it.height >= 240 }
            return usable.maxWithOrNull(compareBy<Size>({ it.height }, { it.width == it.height * 16 / 9 }, { it.width })) ?: options.minByOrNull { kotlin.math.abs(it.height - 480) } ?: Size(640, 480)
        }

        fun displayRotation(context: Context): Int {
            val display = if (android.os.Build.VERSION.SDK_INT >= 30) context.display else @Suppress("DEPRECATION") (context.getSystemService(Context.WINDOW_SERVICE) as WindowManager).defaultDisplay
            return display?.rotation ?: 0
        }
    }
}
