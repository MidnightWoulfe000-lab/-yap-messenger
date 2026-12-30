package org.yapmessenger.app

import android.graphics.BitmapFactory
import android.media.MediaDataSource
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMetadataRetriever
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/**
 * The host's inspection of Flare media (flare engine specification section 3, step 2), with the platform's own calls only.
 * Media from a stranger is hostile until this and the engine's checks have passed, so it is only ever run on a [FlareWorker].
 * The same code reads our own media before it is posted, so the header and the receiver's inspection agree.
 */
internal object FlareProbe {
    fun isClip(media: ByteArray) = media.size > 12 && media[4] == 'f'.code.toByte() && media[5] == 't'.code.toByte() &&
        media[6] == 'y'.code.toByte() && media[7] == 'p'.code.toByte()
    fun isJpeg(media: ByteArray) = media.size > 3 && media[0] == 0xFF.toByte() && media[1] == 0xD8.toByte()

    /** The facts the engine compares with the signed header. Throws when the platform cannot read the media. */
    fun facts(media: ByteArray, onAbort: (() -> Unit) -> Unit): JSONObject = if (isClip(media)) clip(media, onAbort) else photo(media)

    private fun photo(media: ByteArray): JSONObject {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(media, 0, media.size, bounds)
        check(bounds.outWidth > 0 && bounds.outHeight > 0)
        return JSONObject().put("mime", bounds.outMimeType).put("width", bounds.outWidth).put("height", bounds.outHeight)
            .put("duration_ms", 0).put("tracks", JSONArray()).put("location", false)
    }

    private class Bytes(private val data: ByteArray) : MediaDataSource() {
        override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
            if (position >= data.size) return -1
            val n = minOf(size, data.size - position.toInt())
            data.copyInto(buffer, offset, position.toInt(), position.toInt() + n)
            return n
        }
        override fun getSize() = data.size.toLong()
        override fun close() {}
    }

    private fun clip(media: ByteArray, onAbort: (() -> Unit) -> Unit): JSONObject {
        val extractor = MediaExtractor()
        val retriever = MediaMetadataRetriever()
        onAbort { runCatching { extractor.release() }; runCatching { retriever.release() } }
        try {
            extractor.setDataSource(Bytes(media))
            val tracks = JSONArray()
            for (i in 0 until extractor.trackCount) tracks.put(extractor.getTrackFormat(i).getString(MediaFormat.KEY_MIME).orEmpty())
            retriever.setDataSource(Bytes(media))
            fun number(key: Int) = retriever.extractMetadata(key)?.toLongOrNull()?.coerceIn(0, Int.MAX_VALUE.toLong()) ?: 0
            return JSONObject().put("width", number(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH))
                .put("height", number(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT))
                .put("duration_ms", number(MediaMetadataRetriever.METADATA_KEY_DURATION))
                .put("tracks", tracks)
                .put("location", retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_LOCATION) != null)
        } finally {
            runCatching { extractor.release() }
            runCatching { retriever.release() }
        }
    }

    /**
     * A photo in the only two shapes the wire format takes: a simple lossy WebP (one `VP8 ` chunk) or a baseline JPEG with no
     * metadata segments. Android's encoders may add a colour profile; it is taken out without re-encoding. Null when the picture
     * cannot be put in that shape (lossless, animated or progressive).
     */
    fun plainPhoto(media: ByteArray): ByteArray? = if (isJpeg(media)) plainJpeg(media) else plainWebp(media)

    private fun ascii(media: ByteArray, at: Int, text: String) = at + text.length <= media.size && text.indices.all { media[at + it] == text[it].code.toByte() }
    private fun little(media: ByteArray, at: Int) = (0..3).fold(0L) { sum, i -> sum or ((media[at + i].toLong() and 255) shl (8 * i)) }

    private fun plainWebp(media: ByteArray): ByteArray? {
        if (media.size < 20 || !ascii(media, 0, "RIFF") || !ascii(media, 8, "WEBP")) return null
        var at = 12
        var picture: ByteArray? = null
        while (at + 8 <= media.size) {
            val length = little(media, at + 4)
            if (length > media.size - at - 8) return null
            if (ascii(media, at, "VP8L") || ascii(media, at, "ANIM") || ascii(media, at, "ANMF")) return null
            if (ascii(media, at, "VP8 ")) { if (picture != null) return null; picture = media.copyOfRange(at + 8, at + 8 + length.toInt()) }
            at += 8 + length.toInt() + (length.toInt() and 1)
        }
        val data = picture ?: return null
        val padded = data.size + (data.size and 1)
        val out = java.nio.ByteBuffer.allocate(20 + padded).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        out.put("RIFF".toByteArray()).putInt(12 + padded).put("WEBPVP8 ".toByteArray()).putInt(data.size).put(data)
        return out.array()
    }

    private fun plainJpeg(media: ByteArray): ByteArray? {
        val out = ByteArrayOutputStream(media.size)
        out.write(media, 0, 2)
        var at = 2
        while (at + 4 <= media.size && media[at] == 0xFF.toByte()) {
            val marker = media[at + 1].toInt() and 255
            val length = ((media[at + 2].toInt() and 255) shl 8) or (media[at + 3].toInt() and 255)
            if (length < 2 || at + 2 + length > media.size) return null
            when {
                marker == 0xE0 -> if (out.size() == 2) out.write(media, at, 2 + length)
                marker in 0xE1..0xEF || marker == 0xFE -> {}
                marker == 0xDB || marker == 0xC0 || marker == 0xC4 || marker == 0xDD -> out.write(media, at, 2 + length)
                marker == 0xDA -> {
                    // The scan runs to the first marker that is not stuffing or a restart, which must be the end.
                    var end = at + 2 + length
                    while (end + 1 < media.size) {
                        if (media[end] == 0xFF.toByte()) {
                            val next = media[end + 1].toInt() and 255
                            if (next == 0xD9) { out.write(media, at, end + 2 - at); return out.toByteArray() }
                            if (next != 0 && next !in 0xD0..0xD7) return null
                            end += 2
                        } else end++
                    }
                    return null
                }
                else -> return null
            }
            at += 2 + length
        }
        return null
    }
}
