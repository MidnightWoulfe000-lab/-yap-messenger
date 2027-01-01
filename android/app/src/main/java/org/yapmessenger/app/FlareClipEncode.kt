package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import android.media.MediaMuxer
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.opengl.GLES11Ext
import android.opengl.GLES20
import android.opengl.GLUtils
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.Surface
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CancellationException
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit

/*
 * The one encode of a flare clip, with Android's own MediaExtractor, MediaCodec, OpenGL and MediaMuxer. The camera's good-quality
 * master is decoded, trimmed to 9:16 as the preview showed it, scaled to the flare size, thinned to 15 frames a second, has the caption drawn on every frame and is encoded at a
 * bitrate chosen from its length so that the file fills most of the bytes a flare may take. The sound is copied as recorded (it is
 * already AAC at the flare's bitrate), so it is encoded only once and stays in step. Nothing but picture and sound is written.
 */

/** The sums behind the encode, kept apart from Android so that they can be tested. */
internal object FlareClipPlan {
    const val MAX_DURATION_US = 15_000_000L
    /** Past these, more bits make little visible difference at flare sizes and 15 frames a second. */
    const val HEVC_CEILING = 2_000_000
    const val AVC_CEILING = 3_000_000
    const val FLOOR = 30_000

    /** What the first encode aims for, leaving room for an encoder that runs over (236,000 of 256,000 bytes). */
    fun aim(maxBytes: Int) = (maxBytes * 236L / 256).toInt()

    /** The output size in the master's own orientation: within the profile's sides either way round, never enlarged, both sides even. */
    fun fit(width: Int, height: Int, longLimit: Int, shortLimit: Int): Pair<Int, Int> {
        // Encoders take even sides only.
        val longEdge = longLimit / 2 * 2
        val shortEdge = shortLimit / 2 * 2
        val scale = minOf(1.0, longEdge.toDouble() / maxOf(width, height), shortEdge.toDouble() / minOf(width, height))
        fun side(from: Int): Int {
            val scaled = Math.round(from * scale).toInt()
            // 1280x720 comes to 853.3 wide; rounding up to 854 keeps the shape.
            return if (scaled == longEdge - 1 && from == maxOf(width, height)) longEdge else (scaled / 2 * 2).coerceAtLeast(2)
        }
        return side(width) to side(height)
    }

    /** Bytes the MP4 wrapper takes: a fixed part and a few for each frame and sound packet. */
    fun overhead(videoFrames: Int, audioPackets: Int) = 1_500 + 16 * videoFrames + 8 * audioPackets

    fun videoBitrate(maxBytes: Int, durationUs: Long, audioBytes: Int, overhead: Int, hevc: Boolean): Int {
        val bytes = (aim(maxBytes) - audioBytes - overhead).coerceAtLeast(0)
        val bits = bytes * 8L * 1_000_000L / durationUs.coerceAtLeast(500_000L)
        return bits.coerceIn(FLOOR.toLong(), (if (hevc) HEVC_CEILING else AVC_CEILING).toLong()).toInt()
    }

    /** The bitrate for the second go after a file of [size] bytes came out too big: scaled by how far the picture ran over, less a margin. */
    fun retryBitrate(maxBytes: Int, previous: Int, size: Long, audioBytes: Int, overhead: Int): Int {
        val wanted = (aim(maxBytes) - audioBytes - overhead).coerceAtLeast(1_000)
        val got = (size - audioBytes - overhead).coerceAtLeast(wanted.toLong())
        return (previous * wanted.toDouble() / got * 0.92).toInt().coerceAtLeast(FLOOR / 2)
    }

    /**
     * How much to shrink the picture's sides for the second go. An encoder cannot go below a certain number of bits for each pixel,
     * so a file that ran far over needs a smaller picture as well as a lower bitrate; a small overrun needs only the bitrate.
     */
    fun retryScale(maxBytes: Int, size: Long): Double {
        val over = size.toDouble() / aim(maxBytes)
        return if (over <= 1.1) 1.0 else (kotlin.math.sqrt(1 / over) * 0.8).coerceAtLeast(0.4)
    }

    /** Keeps frames evenly so that no more than [fps] a second are left, whatever the camera delivered. Times are in microseconds. */
    class Pacer(fps: Int) {
        private val step = 1_000_000.0 / fps
        private var due = 0.0
        fun keep(timeUs: Long): Boolean {
            // A camera's frames arrive a few milliseconds early or late; that must not lose a frame.
            if (timeUs + 8_000 < due) return false
            due += step
            if (due <= timeUs) due = timeUs + step
            return true
        }
    }
}

internal class FlareClipException(val reason: Reason, cause: Throwable? = null) : Exception(reason.name, cause) {
    enum class Reason { TooBig, NoSpace, Failed }
}

internal data class FlareClipResult(val width: Int, val height: Int, val rotation: Int, val bytes: Long, val videoBitrate: Int, val codec: ClipVideo, val attempts: Int)

internal object FlareClipEncoder {
    /**
     * Encodes [master] to [out] (a file that does not exist yet) within [profile], trying [codecs] in order. Blocks the calling thread,
     * so never call it from the main thread. On any failure or cancel, [out] is deleted and the master is left as it was.
     */
    fun encode(
        master: File, out: File, caption: String, position: Float, codecs: List<ClipVideo>, profile: FlareProfile = FlareProfile.Standard,
        cancelled: () -> Boolean = { false }, items: List<FlareItem> = emptyList(), progress: (Float) -> Unit = {}
    ): FlareClipResult {
        var done = false
        try {
            val source = Source.read(master)
            var failure: Throwable? = null
            for (codec in codecs) {
                val hevc = codec == ClipVideo.Hevc
                val frames = (source.durationUs * profile.clipFps / 1_000_000L).toInt() + 1
                val overhead = FlareClipPlan.overhead(frames, source.audio.size)
                var bitrate = FlareClipPlan.videoBitrate(profile.clipMaxBytes, source.durationUs, source.audioBytes, overhead, hevc)
                var overran = 0L
                var scale = 1.0
                try {
                    for (attempt in 1..2) {
                        out.delete()
                        // The bar covers the first go in full; a second go, rarely needed, starts it again.
                        val size = run(master, out, source, caption, position, items, codec, bitrate, scale, profile, cancelled, progress)
                        if (out.length() in 1..profile.clipMaxBytes.toLong()) {
                            done = true
                            return FlareClipResult(size.first, size.second, source.rotation, out.length(), bitrate, codec, attempt)
                        }
                        overran = out.length()
                        scale = FlareClipPlan.retryScale(profile.clipMaxBytes, overran)
                        bitrate = FlareClipPlan.retryBitrate(profile.clipMaxBytes, bitrate, out.length(), source.audioBytes, overhead)
                    }
                    throw FlareClipException(FlareClipException.Reason.TooBig, IllegalStateException("$overran bytes"))
                } catch (e: CancellationException) { throw e } catch (e: FlareClipException) { throw e } catch (e: Exception) { failure = e }
            }
            throw FlareClipException(if (outOfSpace(out)) FlareClipException.Reason.NoSpace else FlareClipException.Reason.Failed, failure)
        } catch (e: CancellationException) { throw e } catch (e: FlareClipException) { throw e } catch (e: Exception) {
            throw FlareClipException(if (outOfSpace(out)) FlareClipException.Reason.NoSpace else FlareClipException.Reason.Failed, e)
        } finally {
            if (!done) out.delete()
        }
    }

    fun outOfSpace(file: File) = file.parentFile?.let { it.usableSpace < 1_000_000L } ?: false

    private class Sample(val timeUs: Long, val data: ByteArray)

    private class Source(
        val videoTrack: Int, val width: Int, val height: Int, val rotation: Int, val durationUs: Long,
        /** Taken from both tracks' first times, so that the file starts at nought and sound and picture keep their places. */
        val startUs: Long, val audioFormat: MediaFormat?, val audio: List<Sample>
    ) {
        val audioBytes = audio.sumOf { it.data.size }

        companion object {
            fun read(master: File): Source {
                val rotation: Int
                val retriever = MediaMetadataRetriever()
                try {
                    retriever.setDataSource(master.absolutePath)
                    rotation = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)?.toIntOrNull() ?: 0
                } finally { retriever.release() }
                val extractor = MediaExtractor()
                try {
                    extractor.setDataSource(master.absolutePath)
                    val formats = (0 until extractor.trackCount).map { extractor.getTrackFormat(it) }
                    fun track(prefix: String) = formats.indexOfFirst { it.getString(MediaFormat.KEY_MIME)?.startsWith(prefix) == true }
                    val video = track("video/")
                    require(video >= 0) { "No picture in the clip" }
                    val sound = track("audio/")
                    extractor.selectTrack(video)
                    val videoStart = extractor.sampleTime.coerceAtLeast(0)
                    var videoEnd = videoStart
                    while (extractor.sampleTime >= 0) { videoEnd = maxOf(videoEnd, extractor.sampleTime); if (!extractor.advance()) break }
                    extractor.unselectTrack(video)
                    val samples = ArrayList<Sample>()
                    if (sound >= 0) {
                        extractor.selectTrack(sound)
                        extractor.seekTo(0, MediaExtractor.SEEK_TO_PREVIOUS_SYNC)
                        val buffer = ByteBuffer.allocate(64 * 1024)
                        while (true) {
                            val size = extractor.readSampleData(buffer, 0)
                            if (size < 0) break
                            samples += Sample(extractor.sampleTime, ByteArray(size).also { buffer.position(0); buffer.get(it, 0, size) })
                            buffer.clear()
                            if (!extractor.advance()) break
                        }
                    }
                    val start = minOf(videoStart, samples.firstOrNull()?.timeUs?.coerceAtLeast(0) ?: videoStart)
                    val kept = samples.map { Sample((it.timeUs - start).coerceAtLeast(0), it.data) }.filter { it.timeUs < FlareClipPlan.MAX_DURATION_US - 100_000 }
                    val length = (videoEnd - start + 66_000).coerceAtMost(FlareClipPlan.MAX_DURATION_US)
                    val format = formats[video]
                    return Source(video, format.getInteger(MediaFormat.KEY_WIDTH), format.getInteger(MediaFormat.KEY_HEIGHT), rotation, length, start,
                        if (sound >= 0 && kept.isNotEmpty()) formats[sound] else null, kept)
                } finally { extractor.release() }
            }
        }
    }

    /**
     * The encoder's settings: constant bitrate and, for H.264, the high profile where the encoder has them; a keyframe every 10 seconds.
     * Constant bitrate is needed, not just preferred: from Android 12 the system silently raises a variable bitrate below its own
     * quality floor (about 740 kbit/s at 480p), which would make most clips too big for a flare.
     */
    private fun configure(encoder: MediaCodec, mime: String, width: Int, height: Int, bitrate: Int, fps: Int) {
        val capabilities = encoder.codecInfo.getCapabilitiesForType(mime)
        fun format(extras: Boolean) = MediaFormat.createVideoFormat(mime, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
            if (capabilities.encoderCapabilities.isBitrateModeSupported(MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR))
                setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR)
            if (!extras) return@apply
            if (mime == ClipVideo.Avc.mime) capabilities.profileLevels.filter { it.profile == MediaCodecInfo.CodecProfileLevel.AVCProfileHigh }.maxOfOrNull { it.level }?.let { top ->
                setInteger(MediaFormat.KEY_PROFILE, MediaCodecInfo.CodecProfileLevel.AVCProfileHigh)
                setInteger(MediaFormat.KEY_LEVEL, minOf(top, MediaCodecInfo.CodecProfileLevel.AVCLevel31))
            }
            // Frames out of order cannot be written by MediaMuxer on older phones.
            if (Build.VERSION.SDK_INT >= 29) setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
        }
        try { encoder.configure(format(true), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE) }
        catch (_: Exception) { encoder.reset(); encoder.configure(format(false), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE) }
    }

    /** One pass. Returns the width and height of the coded picture. */
    private fun run(
        master: File, out: File, source: Source, caption: String, position: Float, items: List<FlareItem>, codec: ClipVideo, bitrate: Int, scale: Double, profile: FlareProfile,
        cancelled: () -> Boolean, progress: (Float) -> Unit
    ): Pair<Int, Int> {
        // A shrunk second go uses whole blocks of 16, which every encoder handles.
        fun side(edge: Int) = if (scale < 1.0) (edge * scale).toInt() / 16 * 16 else edge
        val (keptWidth, keptHeight) = FlareImage.kept(source.width, source.height)
        val (width, height) = FlareClipPlan.fit(keptWidth, keptHeight, side(profile.clipLongEdge), side(profile.clipShortEdge))
        val extractor = MediaExtractor()
        var encoder: MediaCodec? = null
        var decoder: MediaCodec? = null
        var input: Surface? = null
        var gl: Gl? = null
        var muxer: MediaMuxer? = null
        var muxing = false
        try {
            extractor.setDataSource(master.absolutePath)
            extractor.selectTrack(source.videoTrack)
            val coded = extractor.getTrackFormat(source.videoTrack)
            val enc = MediaCodec.createEncoderByType(codec.mime).also { encoder = it }
            configure(enc, codec.mime, width, height, bitrate, profile.clipFps)
            input = enc.createInputSurface()
            enc.start()
            val screen = Gl(input, width, height, keptWidth.toFloat() / source.width, keptHeight.toFloat() / source.height).also { gl = it }
            if (items.isNotEmpty() || FlareCaptions.check(caption) == CaptionCheck.Ok) screen.caption(overlay(width, height, source.rotation, caption, position, items))
            // The rotation is written into the new file instead, so the decoder must hand frames over as they were stored.
            coded.setInteger("rotation-degrees", 0)
            val dec = MediaCodec.createDecoderByType(coded.getString(MediaFormat.KEY_MIME)!!).also { decoder = it }
            dec.configure(coded, screen.decoderSurface, null, 0)
            dec.start()
            val mux = MediaMuxer(out.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4).also { muxer = it }
            mux.setOrientationHint(source.rotation)

            val info = MediaCodec.BufferInfo()
            val pacer = FlareClipPlan.Pacer(profile.clipFps)
            var videoTrack = -1
            var audioTrack = -1
            var audioAt = 0
            var inputDone = false
            var decoderDone = false
            var encoderDone = false
            var moved = System.nanoTime()

            fun writeAudio(untilUs: Long) {
                while (audioTrack >= 0 && audioAt < source.audio.size && source.audio[audioAt].timeUs <= untilUs) {
                    val sample = source.audio[audioAt++]
                    val sound = MediaCodec.BufferInfo().apply { set(0, sample.data.size, sample.timeUs, MediaCodec.BUFFER_FLAG_KEY_FRAME) }
                    mux.writeSampleData(audioTrack, ByteBuffer.wrap(sample.data), sound)
                }
            }

            while (!encoderDone) {
                if (cancelled()) throw CancellationException("The person cancelled")
                if (System.nanoTime() - moved > 15_000_000_000L) error("The encoder stopped answering")
                if (!inputDone) {
                    val index = dec.dequeueInputBuffer(2_000)
                    if (index >= 0) {
                        val size = extractor.readSampleData(dec.getInputBuffer(index)!!, 0)
                        val time = extractor.sampleTime
                        if (size < 0 || time - source.startUs >= FlareClipPlan.MAX_DURATION_US) {
                            dec.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM); inputDone = true
                        } else { dec.queueInputBuffer(index, 0, size, time, 0); extractor.advance() }
                        moved = System.nanoTime()
                    }
                }
                if (!decoderDone) {
                    val index = dec.dequeueOutputBuffer(info, 2_000)
                    if (index >= 0) {
                        val time = info.presentationTimeUs - source.startUs
                        val end = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                        val show = info.size > 0 && time >= 0 && time < FlareClipPlan.MAX_DURATION_US && pacer.keep(time)
                        dec.releaseOutputBuffer(index, show)
                        if (show) {
                            screen.drawFrame(time * 1000)
                            progress((time.toFloat() / source.durationUs).coerceIn(0f, 0.99f))
                        }
                        if (end) { enc.signalEndOfInputStream(); decoderDone = true }
                        moved = System.nanoTime()
                    }
                }
                while (!encoderDone) {
                    val index = enc.dequeueOutputBuffer(info, if (decoderDone) 10_000 else 0)
                    if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                        videoTrack = mux.addTrack(enc.outputFormat)
                        source.audioFormat?.let { audioTrack = mux.addTrack(it) }
                        mux.start(); muxing = true
                    } else if (index >= 0) {
                        if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                            check(muxing)
                            writeAudio(info.presentationTimeUs)
                            mux.writeSampleData(videoTrack, enc.getOutputBuffer(index)!!, info)
                        }
                        encoderDone = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                        enc.releaseOutputBuffer(index, false)
                        moved = System.nanoTime()
                    } else break
                }
            }
            writeAudio(FlareClipPlan.MAX_DURATION_US)
            // Stopping writes the index of the file; a full disk shows up here.
            muxing = false
            mux.stop()
            return width to height
        } finally {
            if (muxing) runCatching { muxer?.stop() }
            runCatching { muxer?.release() }
            runCatching { decoder?.stop() }; runCatching { decoder?.release() }
            runCatching { gl?.release() }
            runCatching { encoder?.stop() }; runCatching { encoder?.release() }
            runCatching { input?.release() }
            extractor.release()
        }
    }

    /** The items and caption as a see-through picture of the coded frame: drawn upright for the person, then turned back to how frames are stored. */
    private fun overlay(width: Int, height: Int, rotation: Int, caption: String, position: Float, items: List<FlareItem>): Bitmap {
        val sideways = rotation % 180 != 0
        val upright = Bitmap.createBitmap(if (sideways) height else width, if (sideways) width else height, Bitmap.Config.ARGB_8888)
        FlareItems.paint(Canvas(upright), upright.width, upright.height, items)
        if (FlareCaptions.check(caption) == CaptionCheck.Ok) FlareCaptions.paint(Canvas(upright), upright.width, upright.height, caption, position)
        return if (rotation == 0) upright else Bitmap.createBitmap(upright, 0, 0, upright.width, upright.height, Matrix().apply { postRotate(360f - rotation) }, true)
    }

    /** OpenGL drawing into the encoder's surface: the decoded frame, then the caption over it. Used from one thread only. */
    private class Gl(
        target: Surface, private val width: Int, private val height: Int,
        /** How much of the decoded frame is kept, across and down, from its middle. */
        keptAcross: Float, keptDown: Float
    ) {
        private val left = (1 - keptAcross) / 2
        private val low = (1 - keptDown) / 2
        private val middle = floatArrayOf(left, low, 1 - left, low, left, 1 - low, 1 - left, 1 - low)
        private var display: EGLDisplay = EGL14.EGL_NO_DISPLAY
        private var context: EGLContext = EGL14.EGL_NO_CONTEXT
        private var surface: EGLSurface = EGL14.EGL_NO_SURFACE
        private val thread = HandlerThread("flare-frames")
        private var texture: SurfaceTexture? = null
        private val arrived = Semaphore(0)
        private val matrix = FloatArray(16)
        private var videoTexture = 0
        private var captionTexture = 0
        private var videoProgram = 0
        private var captionProgram = 0
        lateinit var decoderSurface: Surface

        init {
            try { start(target) } catch (e: Exception) { release(); throw e }
        }

        private fun start(target: Surface) {
            display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
            val version = IntArray(2)
            check(EGL14.eglInitialize(display, version, 0, version, 1)) { "No OpenGL" }
            val wanted = intArrayOf(
                EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8,
                EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT, EGL_RECORDABLE_ANDROID, 1, EGL14.EGL_NONE
            )
            val configs = arrayOfNulls<EGLConfig>(1)
            val count = IntArray(1)
            check(EGL14.eglChooseConfig(display, wanted, 0, configs, 0, 1, count, 0) && count[0] > 0) { "No OpenGL setup for recording" }
            context = EGL14.eglCreateContext(display, configs[0], EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0)
            surface = EGL14.eglCreateWindowSurface(display, configs[0], target, intArrayOf(EGL14.EGL_NONE), 0)
            check(EGL14.eglMakeCurrent(display, surface, surface, context)) { "OpenGL could not start" }
            videoProgram = program("#extension GL_OES_EGL_image_external : require\nprecision mediump float; varying vec2 at; uniform samplerExternalOES picture; void main() { gl_FragColor = texture2D(picture, at); }")
            captionProgram = program("precision mediump float; varying vec2 at; uniform sampler2D picture; void main() { gl_FragColor = texture2D(picture, at); }")
            videoTexture = newTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES)
            thread.start()
            val frames = SurfaceTexture(videoTexture).also { texture = it }
            frames.setOnFrameAvailableListener({ arrived.release() }, Handler(thread.looper))
            decoderSurface = Surface(frames)
        }

        fun caption(bitmap: Bitmap) {
            captionTexture = newTexture(GLES20.GL_TEXTURE_2D)
            GLUtils.texImage2D(GLES20.GL_TEXTURE_2D, 0, bitmap, 0)
        }

        /** Waits for the frame the decoder just released, draws it and hands it to the encoder with its time. */
        fun drawFrame(timeNs: Long) {
            check(arrived.tryAcquire(5, TimeUnit.SECONDS)) { "A frame did not arrive" }
            val frames = texture!!
            frames.updateTexImage()
            frames.getTransformMatrix(matrix)
            GLES20.glViewport(0, 0, width, height)
            GLES20.glDisable(GLES20.GL_BLEND)
            // Frames from the decoder: the texture's own transform says which way up they are.
            quad(videoProgram, GLES11Ext.GL_TEXTURE_EXTERNAL_OES, videoTexture, middle, matrix)
            if (captionTexture != 0) {
                GLES20.glEnable(GLES20.GL_BLEND)
                // Android bitmaps have their colours already multiplied by their transparency.
                GLES20.glBlendFunc(GLES20.GL_ONE, GLES20.GL_ONE_MINUS_SRC_ALPHA)
                // A bitmap's first row is its top, so the corners are the other way up.
                quad(captionProgram, GLES20.GL_TEXTURE_2D, captionTexture, floatArrayOf(0f, 1f, 1f, 1f, 0f, 0f, 1f, 0f), identity)
            }
            EGLExt.eglPresentationTimeANDROID(display, surface, timeNs)
            check(EGL14.eglSwapBuffers(display, surface)) { "The encoder did not take the frame" }
        }

        private val identity = FloatArray(16).also { android.opengl.Matrix.setIdentityM(it, 0) }
        private fun floats(values: FloatArray) = ByteBuffer.allocateDirect(values.size * 4).order(ByteOrder.nativeOrder()).asFloatBuffer().apply { put(values); position(0) }
        private val corners = floats(floatArrayOf(-1f, -1f, 1f, -1f, -1f, 1f, 1f, 1f))

        private fun quad(program: Int, kind: Int, name: Int, coordinates: FloatArray, transform: FloatArray) {
            GLES20.glUseProgram(program)
            GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
            GLES20.glBindTexture(kind, name)
            val position = GLES20.glGetAttribLocation(program, "position")
            val coordinate = GLES20.glGetAttribLocation(program, "coordinate")
            GLES20.glUniformMatrix4fv(GLES20.glGetUniformLocation(program, "transform"), 1, false, transform, 0)
            GLES20.glEnableVertexAttribArray(position)
            GLES20.glVertexAttribPointer(position, 2, GLES20.GL_FLOAT, false, 0, corners)
            GLES20.glEnableVertexAttribArray(coordinate)
            GLES20.glVertexAttribPointer(coordinate, 2, GLES20.GL_FLOAT, false, 0, floats(coordinates))
            GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4)
        }

        private fun newTexture(kind: Int): Int {
            val names = IntArray(1)
            GLES20.glGenTextures(1, names, 0)
            GLES20.glBindTexture(kind, names[0])
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR)
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR)
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_S, GLES20.GL_CLAMP_TO_EDGE)
            GLES20.glTexParameteri(kind, GLES20.GL_TEXTURE_WRAP_T, GLES20.GL_CLAMP_TO_EDGE)
            return names[0]
        }

        private fun program(fragment: String): Int {
            val vertex = "attribute vec4 position; attribute vec4 coordinate; uniform mat4 transform; varying vec2 at; void main() { gl_Position = position; at = (transform * coordinate).xy; }"
            val program = GLES20.glCreateProgram()
            for ((type, text) in listOf(GLES20.GL_VERTEX_SHADER to vertex, GLES20.GL_FRAGMENT_SHADER to fragment)) {
                val shader = GLES20.glCreateShader(type)
                GLES20.glShaderSource(shader, text)
                GLES20.glCompileShader(shader)
                GLES20.glAttachShader(program, shader)
                GLES20.glDeleteShader(shader)
            }
            GLES20.glLinkProgram(program)
            val linked = IntArray(1)
            GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, linked, 0)
            check(linked[0] != 0) { "OpenGL could not build its program" }
            return program
        }

        fun release() {
            if (::decoderSurface.isInitialized) decoderSurface.release()
            texture?.release()
            thread.quitSafely()
            if (display == EGL14.EGL_NO_DISPLAY) return
            EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
            if (surface != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(display, surface)
            if (context != EGL14.EGL_NO_CONTEXT) EGL14.eglDestroyContext(display, context)
            EGL14.eglReleaseThread()
            // The display is shared with the screen's own drawing, so it is not terminated.
        }

        private companion object {
            const val EGL_RECORDABLE_ANDROID = 0x3142
        }
    }
}
