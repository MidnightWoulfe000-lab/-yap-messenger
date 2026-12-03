package org.yapmessenger.app

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.sqrt

/**
 * The loudness shape of a voice note, read from the recording itself on this phone, so the
 * bars in the chat match the sound. Nothing is sent: it is worked out from the decrypted copy
 * that playing a note already makes, and kept only in memory.
 */
internal object VoiceWaveforms {
    private val cache = ConcurrentHashMap<String, FloatArray>()

    fun cached(id: String): FloatArray? = cache[id] ?: if (id == PreviewVoiceId) previewVoiceShape else null

    /** [bars] levels from 0 to 1, or null if the recording cannot be read. */
    suspend fun load(id: String, file: File, bars: Int = VoiceBars): FloatArray? =
        cache[id] ?: withContext(Dispatchers.Default) { runCatching { decode(file, bars) }.getOrNull() }?.also { cache[id] = it }

    private fun decode(file: File, bars: Int): FloatArray? {
        val extractor = MediaExtractor()
        var codec: MediaCodec? = null
        try {
            extractor.setDataSource(file.absolutePath)
            val track = (0 until extractor.trackCount).firstOrNull {
                extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true
            } ?: return null
            extractor.selectTrack(track)
            val format = extractor.getTrackFormat(track)
            val decoder = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
            codec = decoder
            decoder.configure(format, null, null, 0)
            decoder.start()
            // Loudness of each window of about 1,024 samples, in order.
            val windows = ArrayList<Float>()
            var sum = 0.0
            var count = 0
            val info = MediaCodec.BufferInfo()
            var inputDone = false
            var outputDone = false
            var guard = 0
            while (!outputDone && guard++ < 200_000) {
                if (!inputDone) {
                    val inIndex = decoder.dequeueInputBuffer(10_000)
                    if (inIndex >= 0) {
                        val buffer = decoder.getInputBuffer(inIndex)!!
                        val size = extractor.readSampleData(buffer, 0)
                        if (size < 0) {
                            decoder.queueInputBuffer(inIndex, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            inputDone = true
                        } else {
                            decoder.queueInputBuffer(inIndex, 0, size, extractor.sampleTime, 0)
                            extractor.advance()
                        }
                    }
                }
                val outIndex = decoder.dequeueOutputBuffer(info, 10_000)
                if (outIndex >= 0) {
                    val out = decoder.getOutputBuffer(outIndex)
                    if (out != null && info.size > 0) {
                        out.position(info.offset); out.limit(info.offset + info.size)
                        val samples = out.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                        while (samples.hasRemaining()) {
                            val s = samples.get() / 32768.0
                            sum += s * s; count++
                            if (count == 1024) { windows.add(sqrt(sum / count).toFloat()); sum = 0.0; count = 0 }
                        }
                    }
                    decoder.releaseOutputBuffer(outIndex, false)
                    if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) outputDone = true
                }
            }
            if (count > 0) windows.add(sqrt(sum / count).toFloat())
            return levels(windows, bars)
        } finally {
            try { codec?.stop() } catch (_: Exception) {}
            try { codec?.release() } catch (_: Exception) {}
            extractor.release()
        }
    }
}

internal const val VoiceBars = 36

/** Groups loudness windows into [bars] levels from 0 to 1, scaled to the loudest bar. */
internal fun levels(windows: List<Float>, bars: Int): FloatArray? {
    if (windows.isEmpty() || bars <= 0) return null
    val out = FloatArray(bars) { i ->
        val from = i * windows.size / bars
        val to = maxOf(from + 1, (i + 1) * windows.size / bars).coerceAtMost(windows.size)
        if (from >= windows.size) 0f else windows.subList(from, to).average().toFloat()
    }
    val loudest = out.maxOrNull() ?: 0f
    if (loudest <= 0f) return FloatArray(bars)
    // A square root keeps quiet speech visible next to loud parts.
    return FloatArray(bars) { sqrt(out[it] / loudest) }
}
