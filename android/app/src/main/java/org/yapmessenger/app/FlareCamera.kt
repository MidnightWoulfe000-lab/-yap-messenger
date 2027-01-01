package org.yapmessenger.app

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraAccessException
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.CaptureResult
import android.hardware.camera2.TotalCaptureResult
import android.media.ImageReader
import android.media.MediaRecorder
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.util.Range
import android.util.Size
import android.view.Surface
import android.view.TextureView
import android.view.WindowManager
import java.io.ByteArrayOutputStream
import java.io.File

/*
 * Yap's own camera for Flare, built on Android's Camera2 and MediaRecorder (the platform's own classes; CameraX is not a dependency).
 * A photo is a real still from the camera (a preview frame only if that fails). A clip is recorded as a temporary master at much higher
 * quality than a flare allows. Neither is ever sent: FlarePrepare makes the finished file from them and they are then deleted. No
 * location is ever set. Every picture is stamped with the phone's monotonic clock the moment it is taken (FlareDraft).
 */
internal class FlareCamera(
    private val context: Context, private val texture: TextureView, private val video: ClipVideo?, private val onError: (String) -> Unit,
    /** The camera on the screen's side, when the phone has one. */
    private val wantFront: Boolean = false
) {
    private val manager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
    private val thread = HandlerThread("flare-camera").apply { start() }
    private val handler = Handler(thread.looper)
    @Volatile private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    @Volatile private var recorder: MediaRecorder? = null
    private var reader: ImageReader? = null
    private var sensorOrientation = 90
    private var front = false
    private var autofocus = emptySet<Int>()
    private var stabilises = false
    private var frameRates = emptyList<Range<Int>>()
    private var photoPreview = Size(640, 480)
    private var stillSize: Size? = null
    private var recordSize = Size(640, 480)
    private var clipMode = false
    /** The size of the preview's buffers now: what the screen's shape is taken from. */
    var size: Size = Size(640, 480); private set
    @Volatile private var closed = false
    /** The camera is open and ours: false once Android has taken it away. */
    val alive: Boolean get() = !closed && device != null
    /** Told about each preview result while a still is waiting for focus and exposure. */
    @Volatile private var watching: ((CaptureResult) -> Unit)? = null
    private var previewRequest: CaptureRequest.Builder? = null

    private val results = object : CameraCaptureSession.CaptureCallback() {
        override fun onCaptureCompleted(session: CameraCaptureSession, request: CaptureRequest, result: TotalCaptureResult) { watching?.invoke(result) }
    }

    @SuppressLint("MissingPermission")
    fun open(onReady: () -> Unit) {
        if (context.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) { onError("Allow the camera to take a flare."); return }
        val facing = if (wantFront) CameraCharacteristics.LENS_FACING_FRONT else CameraCharacteristics.LENS_FACING_BACK
        val id = manager.cameraIdList.firstOrNull { manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == facing }
            ?: manager.cameraIdList.firstOrNull()
        if (id == null) { onError("This phone has no camera Yap can use."); return }
        try {
            val characteristics = manager.getCameraCharacteristics(id)
            sensorOrientation = characteristics.get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 90
            front = characteristics.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_FRONT
            autofocus = characteristics.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES)?.toSet().orEmpty()
            stabilises = characteristics.get(CameraCharacteristics.CONTROL_AVAILABLE_VIDEO_STABILIZATION_MODES)
                ?.contains(CameraCharacteristics.CONTROL_VIDEO_STABILIZATION_MODE_ON) == true
            frameRates = characteristics.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)?.toList().orEmpty()
            val map = characteristics.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
            val previewSizes = map?.getOutputSizes(SurfaceTexture::class.java).orEmpty().toList()
            stillSize = chooseStill(map?.getOutputSizes(ImageFormat.JPEG).orEmpty().toList())
            photoPreview = choosePreview(previewSizes, stillSize)
            recordSize = chooseRecord(previewSizes.intersect(map?.getOutputSizes(MediaRecorder::class.java).orEmpty().toSet()))
            size = photoPreview
            manager.openCamera(id, object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) { if (closed) camera.close() else { device = camera; startPreview(onReady) } }
                // Another app, or Android itself, has taken the camera.
                override fun onDisconnected(camera: CameraDevice) { camera.close(); device = null; if (!closed) this@FlareCamera.onError("The camera stopped.") }
                override fun onError(camera: CameraDevice, error: Int) { camera.close(); device = null; this@FlareCamera.onError("The camera could not start.") }
            }, handler)
        } catch (_: CameraAccessException) { onError("The camera could not start.") } catch (_: SecurityException) { onError("Allow the camera to take a flare.") }
    }

    private fun CaptureRequest.Builder.pictureSettings() {
        set(CaptureRequest.CONTROL_MODE, CaptureRequest.CONTROL_MODE_AUTO)
        val focus = if (clipMode) CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_VIDEO else CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE
        if (focus in autofocus) set(CaptureRequest.CONTROL_AF_MODE, focus)
    }

    private fun startPreview(onReady: () -> Unit) {
        val camera = device ?: return
        val surfaceTexture = texture.surfaceTexture ?: return
        runCatching { session?.close() }; session = null
        runCatching { reader?.close() }; reader = null
        surfaceTexture.setDefaultBufferSize(size.width, size.height)
        val surface = Surface(surfaceTexture)
        val still = stillSize?.takeIf { !clipMode }?.let { ImageReader.newInstance(it.width, it.height, ImageFormat.JPEG, 2) }
        reader = still
        try {
            val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply { addTarget(surface); pictureSettings() }
            @Suppress("DEPRECATION")
            camera.createCaptureSession(listOfNotNull(surface, still?.surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(s: CameraCaptureSession) {
                    if (closed) { s.close(); return }
                    session = s
                    previewRequest = request
                    runCatching { s.setRepeatingRequest(request.build(), results, handler) }
                    texture.post(onReady)
                }
                override fun onConfigureFailed(s: CameraCaptureSession) {
                    // A phone that cannot run preview and still together gets the preview alone, and photos are preview frames.
                    if (still != null && !closed) { stillSize = null; startPreview(onReady) } else onError("The camera could not start.")
                }
            }, handler)
        } catch (_: Exception) { onError("The camera could not start.") }
    }

    /** Whether a picture has to be turned a quarter to stand upright, so that its sides change places. */
    fun quarterTurned(rotation: Int): Boolean = orientation(sensorOrientation, rotation, front) % 180 != 0

    /**
     * Takes a still: focus and exposure get a short, bounded time to settle, then the camera takes a full picture. [done] is called once
     * on the main thread with the encoded picture and the moment it was taken, or null when nothing could be taken.
     */
    fun takePhoto(rotation: Int, done: (Pair<ByteArray, Long>?) -> Unit) {
        val camera = device
        val current = session
        val still = reader
        val preview = previewRequest
        if (camera == null || current == null || still == null || preview == null) { done(previewFrame()); return }
        var finished = false
        var takenAt = 0L
        // Runs on the camera thread; only the first answer counts.
        fun finish(bytes: ByteArray?) {
            if (finished) return
            finished = true
            watching = null
            runCatching {
                preview.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_CANCEL)
                current.capture(preview.build(), null, handler)
                preview.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_IDLE)
            }
            texture.post { done(if (bytes != null) bytes to takenAt else previewFrame()) }
        }
        var shooting = false
        fun shoot() {
            if (shooting || finished) return
            shooting = true
            watching = null
            try {
                val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE).apply {
                    addTarget(still.surface); pictureSettings()
                    set(CaptureRequest.JPEG_ORIENTATION, orientation(sensorOrientation, rotation, front))
                    set(CaptureRequest.JPEG_QUALITY, 95.toByte())
                }
                current.capture(request.build(), object : CameraCaptureSession.CaptureCallback() {
                    override fun onCaptureStarted(s: CameraCaptureSession, r: CaptureRequest, timestamp: Long, frameNumber: Long) { takenAt = SystemClock.elapsedRealtime() }
                    override fun onCaptureFailed(s: CameraCaptureSession, r: CaptureRequest, failure: android.hardware.camera2.CaptureFailure) { finish(null) }
                }, handler)
            } catch (_: Exception) { finish(null) }
        }
        still.setOnImageAvailableListener({ source ->
            val bytes = runCatching { source.acquireNextImage()?.use { image -> image.planes[0].buffer.let { b -> ByteArray(b.remaining()).also { b.get(it) } } } }.getOrNull()
            if (takenAt == 0L) takenAt = SystemClock.elapsedRealtime()
            finish(bytes)
        }, handler)
        handler.post {
            try {
                watching = { result ->
                    val focus = result.get(CaptureResult.CONTROL_AF_STATE)
                    val exposure = result.get(CaptureResult.CONTROL_AE_STATE)
                    val focused = focus == null || focus == CaptureResult.CONTROL_AF_STATE_FOCUSED_LOCKED || focus == CaptureResult.CONTROL_AF_STATE_NOT_FOCUSED_LOCKED ||
                        CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE !in autofocus
                    if (focused && exposure != CaptureResult.CONTROL_AE_STATE_SEARCHING) shoot()
                }
                preview.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_START)
                current.capture(preview.build(), results, handler)
                preview.set(CaptureRequest.CONTROL_AF_TRIGGER, CaptureRequest.CONTROL_AF_TRIGGER_IDLE)
                handler.postDelayed({ shoot() }, SETTLE_MS)
                handler.postDelayed({ finish(null) }, STILL_TIMEOUT_MS)
            } catch (_: Exception) { finish(null) }
        }
    }

    /** The fallback: a frame of the live preview at the preview's own size, kept without loss. */
    private fun previewFrame(): Pair<ByteArray, Long>? {
        if (closed || !texture.isAvailable) return null
        val tall = texture.height >= texture.width
        val longSide = maxOf(size.width, size.height)
        val shortSide = minOf(size.width, size.height)
        var bitmap = texture.getBitmap(if (tall) shortSide else longSide, if (tall) longSide else shortSide) ?: return null
        // The front preview is a mirror, as people expect; what is saved is turned back, so that writing in it can be read.
        if (front) bitmap = android.graphics.Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, android.graphics.Matrix().apply { postScale(-1f, 1f) }, true)
        val at = SystemClock.elapsedRealtime()
        return ByteArrayOutputStream().also { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }.toByteArray() to at
    }

    /**
     * Starts recording the master to [file]. Sound is recorded only when [withAudio] (the person allowed the microphone). A clip's
     * stream may be a different shape from a photo's, and [size] says which: [onStarted] comes once frames are being recorded.
     */
    fun startClip(file: File, withAudio: Boolean, rotation: Int, onStarted: () -> Unit, onStopped: () -> Unit) {
        val camera = device ?: return
        val codec = video ?: return
        val surfaceTexture = texture.surfaceTexture ?: return
        if ((file.parentFile?.usableSpace ?: 0L) < MASTER_SPACE) { onError("Your phone is out of space. Free some up to record a clip."); return }
        try {
            session?.close(); session = null
            clipMode = true
            size = recordSize
            @Suppress("DEPRECATION")
            val r = MediaRecorder().also { recorder = it }
            val profile = FlareProfile.Standard
            if (withAudio) r.setAudioSource(MediaRecorder.AudioSource.CAMCORDER)
            r.setVideoSource(MediaRecorder.VideoSource.SURFACE)
            r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            r.setOutputFile(file.absolutePath)
            r.setVideoEncodingBitRate(masterBitrate(recordSize))
            r.setVideoFrameRate(MASTER_FRAME_RATE)
            r.setVideoSize(recordSize.width, recordSize.height)
            r.setVideoEncoder(if (codec == ClipVideo.Hevc) MediaRecorder.VideoEncoder.HEVC else MediaRecorder.VideoEncoder.H264)
            // The sound is recorded at the flare's own settings and copied into the finished clip, so it is encoded only once.
            if (withAudio) { r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC); r.setAudioEncodingBitRate(profile.audioBitrate); r.setAudioSamplingRate(AUDIO_RATE); r.setAudioChannels(1) }
            r.setMaxDuration(FlareRules.CLIP_MAX_SECONDS * 1000)
            r.setOrientationHint(orientation(sensorOrientation, rotation, front))
            r.setOnInfoListener { _, what, _ -> if (what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) onStopped() }
            r.setOnErrorListener { _, _, _ -> onStopped() }
            r.prepare()
            surfaceTexture.setDefaultBufferSize(recordSize.width, recordSize.height)
            val preview = Surface(surfaceTexture)
            val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply {
                addTarget(preview); addTarget(r.surface); pictureSettings()
                if (stabilises) set(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE_ON)
                frameRate(frameRates)?.let { set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
            }
            @Suppress("DEPRECATION")
            camera.createCaptureSession(listOf(preview, r.surface), object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(s: CameraCaptureSession) {
                    // Stopped before it began: the preview has been set up again since.
                    if (recorder !== r || closed) { runCatching { s.close() }; return }
                    session = s
                    runCatching { s.setRepeatingRequest(request.build(), null, handler); r.start() }
                        .onSuccess { texture.post(onStarted) }
                        .onFailure { if (recorder === r) onError("The clip could not start.") }
                }
                override fun onConfigureFailed(s: CameraCaptureSession) { if (recorder === r) onError("The clip could not start.") }
            }, handler)
        } catch (_: Exception) {
            releaseRecorder()
            // The preview's session has gone already, so it is set up again.
            clipMode = false; size = photoPreview
            startPreview {}
            onError("The clip could not start.")
        }
    }

    /** Stops recording. Returns the moment it stopped (the clip counts as taken then) or null when nothing usable was recorded. */
    fun stopClip(): Long? {
        val r = recorder ?: return null
        recorder = null
        val ok = runCatching { r.stop() }.isSuccess
        val at = SystemClock.elapsedRealtime()
        runCatching { r.reset(); r.release() }
        runCatching { session?.close() }; session = null
        clipMode = false
        size = photoPreview
        if (!closed && device != null) startPreview {}
        return if (ok) at else null
    }

    private fun releaseRecorder() { runCatching { recorder?.release() }; recorder = null }

    fun close() {
        closed = true
        watching = null
        releaseRecorder()
        runCatching { session?.close() }; session = null
        runCatching { device?.close() }; device = null
        runCatching { reader?.close() }; reader = null
        thread.quitSafely()
    }

    companion object {
        const val AUDIO_RATE = 16_000
        const val MASTER_FRAME_RATE = 30
        /** Room for a 15-second master and the finished clip. */
        const val MASTER_SPACE = 30_000_000L
        const val SETTLE_MS = 1_200L
        const val STILL_TIMEOUT_MS = 4_000L

        private fun area(s: Size) = s.width.toLong() * s.height
        private fun longSide(s: Size) = maxOf(s.width, s.height)

        /** A still well above the flare's 1,280 but not the whole of a large sensor: the biggest with a long side up to 2,600, else the smallest above. */
        fun chooseStill(options: Collection<Size>): Size? =
            options.filter { longSide(it) <= 2600 }.maxByOrNull(::area)?.takeIf { longSide(it) >= 1280 }
                ?: options.filter { longSide(it) > 2600 }.minByOrNull(::area)
                ?: options.maxByOrNull(::area)

        /** The largest preview up to 1,920 by 1,440 in the same shape as the still. */
        fun choosePreview(options: Collection<Size>, still: Size?): Size {
            val usable = options.filter { it.width <= 1920 && it.height <= 1440 }
            val shaped = usable.filter { still != null && kotlin.math.abs(it.width * still.height - it.height * still.width) * 50 <= it.height * still.width }
            return shaped.maxByOrNull(::area) ?: usable.maxByOrNull(::area) ?: options.minByOrNull(::area) ?: Size(640, 480)
        }

        /** The master: 720p if the camera has it, else the biggest up to 1080p (16:9 first), else the smallest there is. */
        fun chooseRecord(options: Collection<Size>): Size =
            options.firstOrNull { it.width == 1280 && it.height == 720 }
                ?: options.filter { it.width <= 1920 && it.height <= 1080 }.maxWithOrNull(compareBy<Size>({ it.width * 9 == it.height * 16 }, ::area))
                ?: options.minByOrNull(::area) ?: Size(640, 480)

        /** About 8 bits a second for each pixel: 7 Mbit/s at 720p, far above what the finished clip keeps. */
        fun masterBitrate(size: Size): Int = (size.width.toLong() * size.height * 8).coerceIn(2_000_000L, 12_000_000L).toInt()

        /** A steady 30 frames a second where offered, so that keeping every second one is even; else the nearest range the camera has. */
        fun frameRate(ranges: List<Range<Int>>): Range<Int>? =
            ranges.firstOrNull { it.lower == MASTER_FRAME_RATE && it.upper == MASTER_FRAME_RATE }
                ?: ranges.filter { it.upper == MASTER_FRAME_RATE }.maxByOrNull { it.lower }

        /** How far a picture must be turned to stand upright, for a screen turned [rotation] quarter turns. */
        fun orientation(sensor: Int, rotation: Int, front: Boolean): Int = ((if (front) sensor + rotation * 90 else sensor - rotation * 90) + 360) % 360

        /** Whether there is a camera on each side, so that there is something to switch to. */
        fun hasBothSides(context: Context): Boolean = runCatching {
            val manager = context.getSystemService(Context.CAMERA_SERVICE) as CameraManager
            val sides = manager.cameraIdList.map { manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) }
            CameraCharacteristics.LENS_FACING_BACK in sides && CameraCharacteristics.LENS_FACING_FRONT in sides
        }.getOrDefault(false)

        fun displayRotation(context: Context): Int {
            val display = if (android.os.Build.VERSION.SDK_INT >= 30) context.display else @Suppress("DEPRECATION") (context.getSystemService(Context.WINDOW_SERVICE) as WindowManager).defaultDisplay
            return display?.rotation ?: 0
        }
    }
}
