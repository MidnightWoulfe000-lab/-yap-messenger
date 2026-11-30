package org.yapmessenger.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.net.Uri
import android.media.ExifInterface

/**
 * The most a photo may weigh before it is sent: the small-attachment limit is 262,144 encrypted
 * bytes, which allows a 262,080-byte file; this stays a little under it.
 */
internal const val SmallPhotoMaxBytes = 250_000

/** Compresses a bitmap to a JPEG within [limit] bytes, lowering the quality and then the size. */
internal fun encodeUnderLimit(source: Bitmap, limit: Int = SmallPhotoMaxBytes): ByteArray {
    var bitmap = source
    while (true) {
        for (quality in intArrayOf(90, 80, 70, 60, 50, 40)) {
            val out = java.io.ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)
            if (out.size() <= limit) return out.toByteArray()
        }
        check(bitmap.width > 64 && bitmap.height > 64) { "The picture cannot be made small enough" }
        bitmap = Bitmap.createScaledBitmap(bitmap, bitmap.width * 4 / 5, bitmap.height * 4 / 5, true)
    }
}

/**
 * Reads a picture the person chose, turns it upright, shrinks it to at most 1,600 pixels on its
 * longest side and returns a JPEG that fits the small-attachment limit. Null if it cannot be read.
 */
internal fun preparePhoto(context: Context, uri: Uri): ByteArray? = try {
    val resolver = context.contentResolver
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) null else {
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 3200) sample *= 2
        val raw = resolver.openInputStream(uri)?.use {
            BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample })
        }
        if (raw == null) null else {
            val orientation = resolver.openInputStream(uri)?.use {
                ExifInterface(it).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
            } ?: ExifInterface.ORIENTATION_NORMAL
            val upright = rotated(raw, orientation)
            val longest = maxOf(upright.width, upright.height)
            val sized = if (longest > 1600) Bitmap.createScaledBitmap(upright, upright.width * 1600 / longest, upright.height * 1600 / longest, true) else upright
            encodeUnderLimit(sized)
        }
    }
} catch (_: Throwable) {
    null
}

private fun rotated(bitmap: Bitmap, orientation: Int): Bitmap {
    val matrix = Matrix()
    when (orientation) {
        ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
        ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
        ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
        ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
        ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
        else -> return bitmap
    }
    return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, matrix, true)
}
