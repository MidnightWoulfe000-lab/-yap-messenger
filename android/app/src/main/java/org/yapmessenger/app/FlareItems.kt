package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/*
 * Emoji and still stickers on a flare. Like the caption, they are drawn into the photo, or onto every frame of a clip, while it is
 * encoded, so the flare format is unchanged. Yap contacts no sticker service: a sticker is only ever what the person's own keyboard
 * hands over. They belong to the draft and are kept nowhere else.
 */

/**
 * One emoji or sticker. [x] and [y] are its middle as shares of the picture's width and height, [size] its longest side as a share of
 * the picture's shorter side and [turn] is in degrees, so it lands in the same place on the screen and in the finished file.
 */
internal data class FlareItem(
    val id: Int,
    val emoji: String? = null,
    val sticker: Bitmap? = null,
    /** Width over height of what is drawn. */
    val ratio: Float = 1f,
    val size: Float,
    val x: Float = 0.5f,
    val y: Float = 0.5f,
    val turn: Float = 0f
) {
    val name get() = if (emoji != null) "Emoji $emoji" else "Sticker"
}

internal object FlareItems {
    const val MAX = 10
    const val SMALLEST = 0.1f
    const val LARGEST = 0.9f
    const val EMOJI_SIZE = 0.22f
    const val STICKER_SIZE = 0.4f
    /** The longest side a sticker is kept at: a 1,280 photo is 720 across, so this is never drawn much larger than it is. */
    const val STICKER_EDGE = 720
    /** A picture from a keyboard wider or taller than this is refused before it is decoded. */
    const val STICKER_SOURCE_EDGE = 4096

    /** [items] with one more on top, in the middle; unchanged when full. */
    fun add(items: List<FlareItem>, emoji: String? = null, sticker: Bitmap? = null): List<FlareItem> {
        if (items.size >= MAX || (emoji == null && sticker == null)) return items
        val id = (items.maxOfOrNull { it.id } ?: 0) + 1
        return items + FlareItem(
            id, emoji, sticker, sticker?.let { it.width.toFloat() / it.height } ?: 1f,
            if (emoji != null) EMOJI_SIZE else STICKER_SIZE
        )
    }

    fun front(items: List<FlareItem>, id: Int): List<FlareItem> = items.filter { it.id != id } + items.filter { it.id == id }

    /** Moved by shares of the picture. The middle stays on the picture, so nothing can be taken wholly off it. */
    fun moved(item: FlareItem, dx: Float, dy: Float) = item.copy(x = (item.x + dx).coerceIn(0f, 1f), y = (item.y + dy).coerceIn(0f, 1f))
    fun resized(item: FlareItem, factor: Float) = item.copy(size = (item.size * factor).coerceIn(SMALLEST, LARGEST))
    fun turned(item: FlareItem, degrees: Float) = item.copy(turn = ((item.turn + degrees) % 360f + 360f) % 360f)

    /** The item's width and height on a picture [width] by [height]. */
    fun extent(item: FlareItem, width: Float, height: Float): Pair<Float, Float> {
        val long = item.size * minOf(width, height)
        return if (item.ratio >= 1f) long to long / item.ratio else long * item.ratio to long
    }

    /** The topmost item under a touch, if any. Each takes touches over at least [touch] by [touch], however small or thin it is. */
    fun at(items: List<FlareItem>, x: Float, y: Float, width: Float, height: Float, touch: Float): FlareItem? = items.lastOrNull { item ->
        val turn = Math.toRadians(item.turn.toDouble())
        val dx = x - item.x * width
        val dy = y - item.y * height
        val across = (dx * cos(turn) + dy * sin(turn)).toFloat()
        val down = (dy * cos(turn) - dx * sin(turn)).toFloat()
        val (w, h) = extent(item, width, height)
        abs(across) <= maxOf(w, touch) / 2 && abs(down) <= maxOf(h, touch) / 2
    }

    /**
     * Whether a finger at [x], [y] is on the bin at the bottom middle of the picture, or has gone on down past it, perhaps into the
     * strip under the picture. [density] turns the dp sizes into pixels.
     */
    fun overBin(x: Float, y: Float, width: Float, height: Float, density: Float) =
        abs(x - width / 2) <= BIN_REACH_DP * density && y >= height - (BIN_BOTTOM_DP + BIN_DP / 2f + BIN_REACH_DP) * density

    const val BIN_DP = 56
    const val BIN_BOTTOM_DP = 16
    private const val BIN_REACH_DP = 48

    /** Draws the items onto a picture [width] by [height], the last on top. The screen, the photo and the clip all draw with this. */
    fun paint(canvas: Canvas, width: Int, height: Int, items: List<FlareItem>) {
        if (items.isEmpty()) return
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG or Paint.DITHER_FLAG or Paint.LINEAR_TEXT_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
        for (item in items) {
            val (w, h) = extent(item, width.toFloat(), height.toFloat())
            canvas.save()
            canvas.translate(item.x * width, item.y * height)
            canvas.rotate(item.turn)
            if (item.sticker != null) canvas.drawBitmap(item.sticker, null, RectF(-w / 2, -h / 2, w / 2, h / 2), paint)
            else if (item.emoji != null) {
                // Measured and drawn at one text size and then scaled, so the glyph keeps its shape at every picture size.
                paint.textSize = 200f
                paint.color = android.graphics.Color.BLACK
                val wide = paint.measureText(item.emoji).coerceAtLeast(1f)
                val metrics = paint.fontMetrics
                canvas.scale(w / wide, w / wide)
                canvas.drawText(item.emoji, -wide / 2, -(metrics.ascent + metrics.descent) / 2, paint)
            }
            canvas.restore()
        }
    }

    /** True for a GIF or an animated WebP or PNG, of which only the first picture is kept. */
    fun animated(bytes: ByteArray) = looksLikeGif(bytes) || isAnimatedWebp(bytes) ||
        (isPng(bytes) && String(bytes, 0, minOf(bytes.size, 4096), Charsets.ISO_8859_1).contains("acTL"))

    /**
     * A still picture from a keyboard's bytes, at most [STICKER_EDGE] on its longest side, or null when it is no picture or is too
     * large. The bytes are not trusted: the size is read before anything is decoded. Blocking: not for the main thread.
     */
    fun decode(bytes: ByteArray): Bitmap? = try {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth !in 1..STICKER_SOURCE_EDGE || bounds.outHeight !in 1..STICKER_SOURCE_EDGE) null else {
            var sample = 1
            while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= STICKER_EDGE) sample *= 2
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })?.let {
                val longest = maxOf(it.width, it.height)
                if (longest <= STICKER_EDGE) it
                else Bitmap.createScaledBitmap(it, (it.width * STICKER_EDGE / longest).coerceAtLeast(1), (it.height * STICKER_EDGE / longest).coerceAtLeast(1), true)
            }
        }
    } catch (_: Throwable) { null }
}
