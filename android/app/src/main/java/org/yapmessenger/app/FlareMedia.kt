package org.yapmessenger.app

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File

/*
 * Flare's media: built-in encoders only. Photos are re-encoded as WebP with Android's own Bitmap.compress. WebP rather than JPEG
 * because it is smaller for the same look (the flare has to travel over slow links later), every Android version Yap supports
 * decodes it (API 18 and up), and Bitmap.compress writes only the picture: no location, camera, date or thumbnail. Clips are made by
 * the camera screen with MediaRecorder (hardware H.264 or HEVC, AAC sound), so no codec library is added.
 */

internal object FlareImage {
    /** Longest side of a flare photo, in pixels. */
    const val MAX_EDGE = 720
    const val QUALITY = 60

    private val format: Bitmap.CompressFormat
        get() = if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else @Suppress("DEPRECATION") Bitmap.CompressFormat.WEBP

    /** A picture already in memory (a camera frame) as a clean, shrunk WebP. */
    fun encode(source: Bitmap): ByteArray {
        val scale = MAX_EDGE.toFloat() / maxOf(source.width, source.height)
        val bitmap = if (scale < 1f) Bitmap.createScaledBitmap(source, (source.width * scale).toInt().coerceAtLeast(1), (source.height * scale).toInt().coerceAtLeast(1), true) else source
        return ByteArrayOutputStream().also { bitmap.compress(format, QUALITY, it) }.toByteArray()
    }

    /**
     * Any encoded picture (for example a JPEG that carries a location) re-encoded without its metadata. The picture is turned upright
     * using its orientation tag first, because that tag is thrown away. Returns null when the bytes are not a picture.
     */
    fun reencode(bytes: ByteArray): ByteArray? {
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
        }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)
        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
        }
        val upright = if (matrix.isIdentity) decoded else Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
        return encode(upright)
    }

    /**
     * True when the file still carries metadata: a JPEG APP1 (Exif or XMP) or APP13 segment, or a WebP EXIF, XMP or ICC chunk.
     * Only looks at the container, so it needs no Android classes.
     */
    fun hasMetadata(bytes: ByteArray): Boolean {
        if (bytes.size > 12 && String(bytes, 0, 4, Charsets.ISO_8859_1) == "RIFF" && String(bytes, 8, 4, Charsets.ISO_8859_1) == "WEBP") {
            var at = 12
            while (at + 8 <= bytes.size) {
                val name = String(bytes, at, 4, Charsets.ISO_8859_1)
                val size = (bytes[at + 4].toLong() and 0xff) or ((bytes[at + 5].toLong() and 0xff) shl 8) or
                    ((bytes[at + 6].toLong() and 0xff) shl 16) or ((bytes[at + 7].toLong() and 0xff) shl 24)
                if (name == "EXIF" || name == "XMP " || name == "ICCP") return true
                at += 8 + size.toInt() + (size.toInt() and 1)
            }
            return false
        }
        if (bytes.size > 4 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xD8.toByte()) {
            var at = 2
            while (at + 4 <= bytes.size && bytes[at] == 0xFF.toByte()) {
                val marker = bytes[at + 1].toInt() and 0xff
                if (marker == 0xE1 || marker == 0xED || marker == 0xFE) return true
                if (marker == 0xDA) return false
                at += 2 + (((bytes[at + 2].toInt() and 0xff) shl 8) or (bytes[at + 3].toInt() and 0xff))
            }
        }
        return false
    }
}

internal object FlareEncoders {
    /** The video encoders this phone has, with whether each is hardware. Android 10 says so; before that, the vendor's name has to do. */
    fun installed(): List<EncoderCandidate> = runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { it.isEncoder }.flatMap { info ->
            info.supportedTypes.filter { it.startsWith("video/") }.map { EncoderCandidate(it, isHardware(info)) }
        }
    }.getOrDefault(emptyList())

    private fun isHardware(info: MediaCodecInfo): Boolean =
        if (Build.VERSION.SDK_INT >= 29) info.isHardwareAccelerated && !info.isSoftwareOnly
        else !info.name.startsWith("OMX.google.", true) && !info.name.startsWith("c2.android.", true) && !info.name.contains(".sw.", true)

    fun choose(): ClipVideo? = chooseClipEncoder(installed())
}

/** Where Yap's own copies of flares live. Emptied when the app starts and when Flare is switched off. */
internal object FlareFiles {
    private const val FOLDER = "flare"
    fun folder(context: Context) = File(context.cacheDir, FOLDER).apply { mkdirs() }
    fun clear(context: Context) { File(context.cacheDir, FOLDER).deleteRecursively() }
    fun newFile(context: Context, extension: String) = File(folder(context), "f-${System.nanoTime()}.$extension")
}

/** "Save to my phone": only ever on a tap. Android 10 and up write into the gallery with no permission; older phones are asked where. */
internal object FlareSaver {
    val needsPicker get() = Build.VERSION.SDK_INT < 29

    fun mimeOf(post: FlarePost) = if (post.kind == FlareKind.Clip) "video/mp4" else "image/webp"
    fun nameOf(post: FlarePost) = "yap-flare-${post.id.take(8)}." + if (post.kind == FlareKind.Clip) "mp4" else "webp"

    /** Copies the file into the gallery (Android 10 and up). Returns true when it was saved. */
    fun saveToGallery(context: Context, post: FlarePost): Boolean {
        val source = post.file?.takeIf { it.isFile } ?: return false
        if (needsPicker) return false
        val clip = post.kind == FlareKind.Clip
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, nameOf(post))
            put(MediaStore.MediaColumns.MIME_TYPE, mimeOf(post))
            put(MediaStore.MediaColumns.RELATIVE_PATH, (if (clip) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES) + "/Yap")
        }
        val collection = if (clip) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val resolver = context.contentResolver
        val uri = resolver.insert(collection, values) ?: return false
        return runCatching { resolver.openOutputStream(uri)!!.use { out -> source.inputStream().use { it.copyTo(out) } }; true }
            .getOrElse { resolver.delete(uri, null, null); false }
    }

    /** Copies the file to a place the person chose with the system's save dialog (Android 9 and older). */
    fun copyTo(context: Context, post: FlarePost, uri: android.net.Uri): Boolean {
        val source = post.file?.takeIf { it.isFile } ?: return false
        return runCatching { context.contentResolver.openOutputStream(uri)!!.use { out -> source.inputStream().use { it.copyTo(out) } }; true }.getOrDefault(false)
    }
}

internal enum class CaptionCheck { Ok, Empty, TooLong }

/**
 * Snapchat-style captions (owner decision, 20 December 2026): text drawn onto the picture while it is encoded, so the flare format is
 * unchanged. At most 80 characters, shown on one or two lines in a translucent band that can sit anywhere from the top to the bottom.
 * Photos only in this stage: burning text into a clip needs a decode, draw and encode pass through MediaCodec and OpenGL that is not built.
 */
internal object FlareCaptions {
    const val MAX_CHARS = 80
    const val MAX_LINES = 2

    /** Spaces and line breaks are squeezed to single spaces, so the 80 characters are what is drawn. */
    fun clean(text: String) = text.trim().replace(Regex("\\s+"), " ")

    fun check(text: String): CaptionCheck = clean(text).let { if (it.isEmpty()) CaptionCheck.Empty else if (it.length > MAX_CHARS) CaptionCheck.TooLong else CaptionCheck.Ok }

    /** The picture with the caption drawn on it. [position] is 0 (band at the top) to 1 (band at the bottom). Returns null if the text is refused. */
    fun draw(source: Bitmap, text: String, position: Float): Bitmap? {
        if (check(text) != CaptionCheck.Ok) return null
        val out = source.copy(Bitmap.Config.ARGB_8888, true) ?: return null
        val width = out.width
        val pad = width * 0.04f
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.WHITE; textSize = width * 0.055f; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD) }
        val layout = StaticLayout.Builder.obtain(clean(text), 0, clean(text).length, paint, (width - 2 * pad).toInt())
            .setAlignment(Layout.Alignment.ALIGN_CENTER).setMaxLines(MAX_LINES).setEllipsize(TextUtils.TruncateAt.END).build()
        val band = layout.height + 2 * pad
        val top = (position.coerceIn(0f, 1f) * (out.height - band)).coerceAtLeast(0f)
        val canvas = Canvas(out)
        canvas.drawRect(0f, top, width.toFloat(), top + band, Paint().apply { color = Color.argb(165, 0, 0, 0) })
        canvas.save(); canvas.translate(pad, top + pad); layout.draw(canvas); canvas.restore()
        return out
    }

    /** An encoded flare photo with the caption burned in, as a clean WebP again. Null when the caption is refused or the bytes are no picture. */
    fun burnIn(photo: ByteArray, text: String, position: Float): ByteArray? {
        val decoded = BitmapFactory.decodeByteArray(photo, 0, photo.size) ?: return null
        val drawn = draw(decoded, text, position) ?: return null
        return FlareImage.encode(drawn)
    }
}
