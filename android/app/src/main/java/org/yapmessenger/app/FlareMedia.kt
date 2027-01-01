package org.yapmessenger.app

import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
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
import androidx.compose.ui.graphics.toArgb
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.text.BreakIterator

/*
 * Flare's media: built-in encoders only. Photos are encoded as WebP with Android's own Bitmap.compress (JPEG if the phone's WebP
 * encoder is poor), following section 3 of the flare engine specification. WebP comes first because it is smaller for the same look,
 * and Bitmap.compress writes only the picture: no location, camera, date or thumbnail. Clips are recorded by the camera screen with
 * MediaRecorder as a good-quality temporary master and encoded once to the flare limits (FlareClipEncode.kt). No codec library is added.
 */

/**
 * The limits one finished flare is encoded to. There is one profile, [Standard], with the specification's limits (section 3); the
 * encoders take it as a value so that the same camera original could later be encoded for another target, which needs a spec change first.
 */
internal data class FlareProfile(
    val photoLongEdge: Int,
    val photoMaxBytes: Int,
    val clipLongEdge: Int,
    val clipShortEdge: Int,
    val clipFps: Int,
    val clipMaxBytes: Int,
    /** The sound is recorded at this rate and copied into the finished clip, so it is encoded only once. */
    val audioBitrate: Int
) {
    companion object {
        val Standard = FlareProfile(
            photoLongEdge = 1280, photoMaxBytes = 102_400,
            clipLongEdge = 854, clipShortEdge = 480, clipFps = 15, clipMaxBytes = 256_000, audioBitrate = 24_000
        )
    }
}

internal object FlareImage {
    private val WEBP_QUALITIES = intArrayOf(80, 70, 60, 50, 40)
    private val JPEG_QUALITIES = intArrayOf(80, 70, 60, 50)
    /** The longest side in sixteenths of the profile's: 1,280, 1,120, 960, 800 and 640 pixels. */
    private val SIZE_STEPS = intArrayOf(16, 14, 12, 10, 8)

    private val webp: Bitmap.CompressFormat
        get() = if (Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else @Suppress("DEPRECATION") Bitmap.CompressFormat.WEBP

    /** A picture already in memory as a clean, shrunk flare photo. Only for pictures that are sure to fit, such as made-up test art. */
    fun encode(source: Bitmap): ByteArray = photo(source) ?: error("The picture does not fit a flare")

    /**
     * The one encode of a flare photo: [source] (upright) is shrunk, made opaque, has [items] and then the caption drawn on it and is compressed.
     * Quality goes from 80 down to 40 as WebP, then 80 down to 50 as JPEG, and each result must pass the same structural check
     * receivers apply. A very detailed picture can still be too big at full size; rather than refuse it, the same steps are then
     * tried at smaller sizes (the specification's 1,280 is a ceiling). Returns null when nothing gets it under the limit.
     */
    fun photo(source: Bitmap, caption: String = "", position: Float = 0f, profile: FlareProfile = FlareProfile.Standard, items: List<FlareItem> = emptyList()): ByteArray? {
        fun attempt(format: Bitmap.CompressFormat, qualities: IntArray, fits: (ByteArray) -> ByteArray?): ByteArray? {
            for (sixteenths in SIZE_STEPS) {
                val flat = flatten(source, profile.photoLongEdge * sixteenths / 16)
                FlareItems.paint(Canvas(flat), flat.width, flat.height, items)
                if (FlareCaptions.check(caption) == CaptionCheck.Ok) FlareCaptions.paint(Canvas(flat), flat.width, flat.height, caption, position)
                for (quality in qualities) fits(ByteArrayOutputStream().also { flat.compress(format, quality, it) }.toByteArray())?.let { return it }
            }
            return null
        }
        // Every size is tried as WebP before JPEG: JPEG is the fallback for a phone whose WebP encoder is poor.
        return attempt(webp, WEBP_QUALITIES) { made -> stripWebpExtras(made).takeIf { it.size <= profile.photoMaxBytes && isSimpleWebp(it) } }
            ?: attempt(Bitmap.CompressFormat.JPEG, JPEG_QUALITIES) { made -> stripJpegExtras(made).takeIf { it.size <= profile.photoMaxBytes && isPlainJpeg(it) } }
    }

    /**
     * The picture at most [maxEdge] on its longest side, on an opaque black background in ARGB_8888 (sRGB), so the encoder writes no
     * alpha chunk and no colour profile. Large pictures are halved first, which averages the pixels instead of skipping them.
     */
    fun flatten(source: Bitmap, maxEdge: Int = FlareProfile.Standard.photoLongEdge): Bitmap {
        var current = source
        while (maxOf(current.width, current.height) >= maxEdge * 2) current = Bitmap.createScaledBitmap(current, current.width / 2, current.height / 2, true)
        val scale = minOf(1f, maxEdge.toFloat() / maxOf(current.width, current.height))
        val width = Math.round(current.width * scale).coerceAtLeast(1)
        val height = Math.round(current.height * scale).coerceAtLeast(1)
        val flat = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        Canvas(flat).apply { drawColor(Color.BLACK); drawBitmap(current, null, Rect(0, 0, width, height), Paint(Paint.FILTER_BITMAP_FLAG or Paint.DITHER_FLAG)) }
        flat.setHasAlpha(false)
        return flat
    }

    /**
     * The part of a camera picture [width] by [height] that a flare keeps: its middle, 9:16 for an upright picture and 16:9 for one
     * held sideways. The preview covers that shape with the same middle (see [cover]), so what is shown is what is saved.
     */
    fun kept(width: Int, height: Int): Pair<Int, Int> {
        val wide = if (width > height) 16 else 9
        val high = 25 - wide
        return if (width.toLong() * high > height.toLong() * wide) Math.round(height * wide / high.toFloat()) to height
        else width to Math.round(width * high / wide.toFloat())
    }

    /** [source] (upright) trimmed to [kept], equally at both sides. */
    fun crop(source: Bitmap): Bitmap {
        val (width, height) = kept(source.width, source.height)
        return if (width == source.width && height == source.height) source
        else Bitmap.createBitmap(source, (source.width - width) / 2, (source.height - height) / 2, width, height)
    }

    /** The size a picture of shape [aspect] (width over height) takes to cover a [width] by [height] space, centred and clipped by it. */
    fun cover(width: Float, height: Float, aspect: Float): Pair<Float, Float> =
        if (aspect > width / height) height * aspect to height else width to width / aspect

    /** Any encoded picture decoded and turned upright by its orientation tag, or null when the bytes are not a picture. */
    fun upright(bytes: ByteArray, maxEdge: Int = FlareProfile.Standard.photoLongEdge): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= maxEdge) sample *= 2
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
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
            ExifInterface.ORIENTATION_TRANSPOSE -> { matrix.postRotate(90f); matrix.postScale(-1f, 1f) }
            ExifInterface.ORIENTATION_TRANSVERSE -> { matrix.postRotate(270f); matrix.postScale(-1f, 1f) }
        }
        return if (matrix.isIdentity) decoded else Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, matrix, true)
    }

    /**
     * Any encoded picture (for example a JPEG that carries a location) re-encoded without its metadata. The picture is turned upright
     * first, because the orientation tag is thrown away. Returns null when the bytes are not a picture or it cannot be made to fit.
     */
    fun reencode(bytes: ByteArray): ByteArray? = upright(bytes)?.let { photo(it) }

    fun startsAsJpeg(m: ByteArray) = m.size >= 3 && m[0] == 0xFF.toByte() && m[1] == 0xD8.toByte() && m[2] == 0xFF.toByte()

    /** Simple lossy WebP: a RIFF `WEBP` file whose only chunk is `VP8 `, with sizes that fill the file exactly (as the engine checks). */
    fun isSimpleWebp(m: ByteArray): Boolean {
        if (m.size < 20 || String(m, 0, 4, Charsets.ISO_8859_1) != "RIFF" || String(m, 8, 8, Charsets.ISO_8859_1) != "WEBPVP8 ") return false
        fun le(at: Int) = (0..3).fold(0L) { n, i -> n or ((m[at + i].toLong() and 0xff) shl (8 * i)) }
        val chunk = le(16)
        return le(4) == m.size - 8L && 20 + chunk + (chunk and 1) == m.size.toLong()
    }

    /**
     * Android 15 writes the sRGB colour profile into every WebP, in the extended form (a `VP8X` header and an `ICCP` chunk), which
     * receivers refuse. An opaque lossy picture needs only its `VP8 ` chunk, so this keeps that one alone. Anything else, such as a
     * lossless or see-through picture, is returned as it was for the check to refuse.
     */
    fun stripWebpExtras(m: ByteArray): ByteArray {
        fun name(at: Int) = String(m, at, 4, Charsets.ISO_8859_1)
        if (m.size < 30 || name(0) != "RIFF" || name(8) != "WEBP" || name(12) != "VP8X") return m
        var at = 12
        while (at + 8 <= m.size) {
            val size = (0..3).fold(0L) { n, i -> n or ((m[at + 4 + i].toLong() and 0xff) shl (8 * i)) }
            val end = at + 8 + size + (size and 1)
            if (end > m.size) return m
            if (name(at) == "ALPH" || name(at) == "ANIM" || name(at) == "VP8L") return m
            if (name(at) == "VP8 ") {
                val chunk = m.copyOfRange(at, end.toInt())
                val riff = 4 + chunk.size
                return "RIFF".toByteArray() + ByteArray(4) { (riff shr (8 * it)).toByte() } + "WEBP".toByteArray() + chunk
            }
            at = end.toInt()
        }
        return m
    }

    /** Removes application and comment segments (for example a colour profile), keeping APP0. Anything unexpected is left for the check to refuse. */
    fun stripJpegExtras(m: ByteArray): ByteArray {
        if (m.size < 4 || m[0] != 0xFF.toByte() || m[1] != 0xD8.toByte()) return m
        val out = ByteArrayOutputStream(m.size).apply { write(m, 0, 2) }
        var at = 2
        while (at + 4 <= m.size && m[at] == 0xFF.toByte()) {
            val marker = m[at + 1].toInt() and 0xff
            if (marker == 0xDA) break
            val length = 2 + (((m[at + 2].toInt() and 0xff) shl 8) or (m[at + 3].toInt() and 0xff))
            if (length < 4 || at + length > m.size) break
            if (marker !in 0xE1..0xEF && marker != 0xFE) out.write(m, at, length)
            at += length
        }
        out.write(m, at, m.size - at)
        return out.toByteArray()
    }

    /** Baseline, single-scan JPEG with no metadata: a copy of the engine's gate (flare/src/media.rs). */
    fun isPlainJpeg(m: ByteArray): Boolean {
        fun b(i: Int) = m[i].toInt() and 0xff
        if (m.size < 4 || b(0) != 0xFF || b(1) != 0xD8 || b(2) != 0xFF) return false
        var at = 2
        var segments = 0
        var frame = false
        while (segments < 64) {
            if (at + 4 > m.size || b(at) != 0xFF) return false
            val marker = b(at + 1)
            val first = segments++ == 0
            when {
                marker == 0xE0 && first -> {}
                marker == 0xDB || marker == 0xC4 || marker == 0xDD -> {}
                marker == 0xC0 && !frame -> frame = true
                marker == 0xDA && frame -> {}
                else -> return false
            }
            val length = (b(at + 2) shl 8) or b(at + 3)
            if (length < 2 || at + 2 + length > m.size) return false
            at += 2 + length
            if (marker != 0xDA) continue
            var i = at
            while (i + 1 < m.size) {
                if (b(i) != 0xFF) i++
                else if (b(i + 1) == 0 || b(i + 1) in 0xD0..0xD7) i += 2
                else return b(i + 1) == 0xD9 && i + 2 == m.size
            }
            return false
        }
        return false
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

    /** A photo is WebP, or JPEG where the phone's WebP encoder was poor, so it is named and typed from its first bytes. */
    private fun jpeg(post: FlarePost) = post.file?.let { file ->
        runCatching { file.inputStream().use { input -> val head = ByteArray(4); input.read(head) == 4 && FlareImage.startsAsJpeg(head) } }.getOrDefault(false)
    } == true
    fun mimeOf(post: FlarePost) = if (post.kind == FlareKind.Clip) "video/mp4" else if (jpeg(post)) "image/jpeg" else "image/webp"
    fun nameOf(post: FlarePost) = "yap-flare-${post.id.take(8)}." + if (post.kind == FlareKind.Clip) "mp4" else if (jpeg(post)) "jpg" else "webp"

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
 * Snapchat-style captions (owner decision, 20 December 2026): text drawn onto the photo, or onto every frame of a clip, while it is
 * encoded, so the flare format is unchanged. At most 80 characters, shown on one or two lines in a translucent band that can sit
 * anywhere from the top to the bottom. The screen, the photo and the clip all draw it with [paint].
 */
internal object FlareCaptions {
    const val MAX_CHARS = 80
    const val MAX_LINES = 2
    /** The caption is always laid out for a picture this wide and then scaled, so lines break the same way at every size. */
    private const val LAYOUT_WIDTH = 1000

    /** Spaces and line breaks are squeezed to single spaces and other control characters dropped, so what is counted is what is drawn. */
    fun clean(text: String) = typed(text).trim()

    /** As [clean], but keeping a space at the end, so that the cursor moves when one is typed. A space at the end wraps nothing. */
    private fun typed(text: String) = text.replace(Regex("\\s+"), " ").filterNot { it.isISOControl() }.trimStart()

    /** Characters as the specification counts them (Unicode scalar values), so an emoji is not counted twice. */
    fun count(text: String) = text.codePointCount(0, text.length)

    /** [text] cut to the limit without splitting an emoji or an accented letter in half. */
    fun limit(text: String): String {
        if (count(text) <= MAX_CHARS) return text
        val breaks = BreakIterator.getCharacterInstance().apply { setText(text) }
        var end = 0
        while (true) {
            val next = breaks.next()
            if (next == BreakIterator.DONE || count(text.substring(0, next)) > MAX_CHARS) break
            end = next
        }
        return text.substring(0, end)
    }

    fun check(text: String): CaptionCheck = clean(text).let { if (it.isEmpty()) CaptionCheck.Empty else if (count(it) > MAX_CHARS) CaptionCheck.TooLong else CaptionCheck.Ok }

    private const val PAD = LAYOUT_WIDTH * 0.04f

    private fun layout(line: String): StaticLayout {
        val paint = TextPaint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG or Paint.LINEAR_TEXT_FLAG).apply {
            color = Color.WHITE; textSize = LAYOUT_WIDTH * 0.055f; typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        }
        return StaticLayout.Builder.obtain(line, 0, line.length, paint, (LAYOUT_WIDTH - 2 * PAD).toInt())
            .setAlignment(Layout.Alignment.ALIGN_CENTER).setMaxLines(MAX_LINES).setEllipsize(TextUtils.TruncateAt.END).build()
    }

    /** Where the band's top goes on a picture [height] tall: [position] is 0 (band at the top) to 1 (band at the bottom). */
    fun top(height: Float, band: Float, position: Float): Float = (position.coerceIn(0f, 1f) * (height - band)).coerceAtLeast(0f)

    /** The band's top and height on a picture [width] by [height]. */
    fun band(width: Int, height: Int, text: String, position: Float): Pair<Float, Float> {
        val band = (layout(typed(text)).height + 2 * PAD) * width / LAYOUT_WIDTH
        return top(height.toFloat(), band, position) to band
    }

    /**
     * How far the band has to be lifted, while it is typed into, to stand clear of the keyboard: [top] and [band] are on the picture,
     * which starts [pictureTop] down the window. The picture itself stays where it is.
     */
    fun lift(top: Float, band: Float, pictureTop: Float, keyboardTop: Float): Float = (pictureTop + top + band - keyboardTop).coerceIn(0f, top)

    /** The place in [text] nearest a tap at [x], [y] on the band of a picture [width] wide. */
    fun cursorAt(width: Int, text: String, x: Float, y: Float): Int {
        val layout = layout(typed(text))
        val scale = width.toFloat() / LAYOUT_WIDTH
        val at = layout.getOffsetForHorizontal(layout.getLineForVertical((y / scale - PAD).toInt()), x / scale - PAD)
        return (0..text.length).firstOrNull { typed(text.substring(0, it)).length >= at } ?: text.length
    }

    /** Draws the band onto a picture [width] by [height], with a text cursor before character [cursor] while it is being typed. */
    fun paint(canvas: Canvas, width: Int, height: Int, text: String, position: Float, cursor: Int? = null) {
        val layout = layout(if (cursor == null) clean(text) else typed(text))
        val scale = width.toFloat() / LAYOUT_WIDTH
        val band = (layout.height + 2 * PAD) * scale
        val top = top(height.toFloat(), band, position)
        canvas.drawRect(0f, top, width.toFloat(), top + band, Paint().apply { color = Color.argb(165, 0, 0, 0) })
        canvas.save(); canvas.translate(0f, top); canvas.scale(scale, scale); canvas.translate(PAD, PAD); layout.draw(canvas)
        if (cursor != null) {
            val at = typed(text.substring(0, cursor.coerceIn(0, text.length))).length.coerceAtMost(layout.text.length)
            val line = layout.getLineForOffset(at)
            val x = layout.getPrimaryHorizontal(at)
            canvas.drawRect(x - 3f, layout.getLineTop(line).toFloat(), x + 3f, layout.getLineBottom(line).toFloat(), Paint().apply { color = Lime.toArgb() })
        }
        canvas.restore()
    }

    /** A camera picture with the caption burned in and encoded once. Null when the caption is refused or the bytes are no picture. */
    fun burnIn(photo: ByteArray, text: String, position: Float): ByteArray? {
        if (check(text) != CaptionCheck.Ok) return null
        return FlareImage.upright(photo)?.let { FlareImage.photo(it, text, position) }
    }
}
