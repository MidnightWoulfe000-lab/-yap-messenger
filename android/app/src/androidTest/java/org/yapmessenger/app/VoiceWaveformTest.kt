package org.yapmessenger.app

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.sin

/** A real AAC recording, quiet for its first half and loud for its second, gives bars that follow it. */
@RunWith(AndroidJUnit4::class)
class VoiceWaveformTest {
    @Test fun barsFollowTheRecording(): Unit = runBlocking {
        val file = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "waveform-test.m4a")
        writeAac(file, seconds = 2, rate = 16_000)
        val bars = VoiceWaveforms.load("waveform-test-${System.nanoTime()}", file)
        assertNotNull("the recording could not be read", bars)
        val quiet = bars!!.copyOfRange(2, bars.size / 2 - 2).average()
        val loud = bars.copyOfRange(bars.size / 2 + 2, bars.size - 2).average()
        assertTrue("quiet half $quiet should be lower than loud half $loud", loud > quiet * 2)
        file.delete()
    }

    private fun writeAac(file: File, seconds: Int, rate: Int) {
        val total = seconds * rate
        val pcm = ShortArray(total) { i ->
            val amplitude = if (i < total / 2) 0.05 else 0.8
            (sin(2 * PI * 440 * i / rate) * amplitude * Short.MAX_VALUE).toInt().toShort()
        }
        val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, rate, 1).apply {
            setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
            setInteger(MediaFormat.KEY_BIT_RATE, 64_000)
        }
        val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC)
        encoder.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        encoder.start()
        val muxer = MediaMuxer(file.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        var track = -1
        var offset = 0
        var inputDone = false
        val info = MediaCodec.BufferInfo()
        while (true) {
            if (!inputDone) {
                val index = encoder.dequeueInputBuffer(10_000)
                if (index >= 0) {
                    val buffer = encoder.getInputBuffer(index)!!
                    buffer.clear()
                    val count = minOf(buffer.capacity() / 2, total - offset)
                    if (count <= 0) {
                        encoder.queueInputBuffer(index, 0, 0, offset * 1_000_000L / rate, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                        inputDone = true
                    } else {
                        val bytes = ByteBuffer.allocate(count * 2).order(ByteOrder.LITTLE_ENDIAN)
                        bytes.asShortBuffer().put(pcm, offset, count)
                        buffer.put(bytes)
                        encoder.queueInputBuffer(index, 0, count * 2, offset * 1_000_000L / rate, 0)
                        offset += count
                    }
                }
            }
            val out = encoder.dequeueOutputBuffer(info, 10_000)
            if (out == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) { track = muxer.addTrack(encoder.outputFormat); muxer.start() }
            else if (out >= 0) {
                val data = encoder.getOutputBuffer(out)!!
                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0 && info.size > 0 && track >= 0) muxer.writeSampleData(track, data, info)
                encoder.releaseOutputBuffer(out, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
        }
        encoder.stop(); encoder.release()
        muxer.stop(); muxer.release()
    }
}
