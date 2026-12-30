package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color as AColor
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader

/** Made-up pictures for the screen tests. The app itself shows only real flares. */
internal object FlareFakeFeed {
    private val colours = listOf(0xFF314CFF.toInt() to 0xFFC7FF3C.toInt(), 0xFFFF7958.toInt() to 0xFF0D1018.toInt(), 0xFF191E2B.toInt() to 0xFF78A4FF.toInt(), 0xFFA06CF5.toInt() to 0xFFC7FF3C.toInt())
    /** A plain gradient picture, as a WebP like a real flare. */
    fun art(seed: Int): ByteArray {
        val (a, b) = colours[seed % colours.size]
        val bitmap = Bitmap.createBitmap(540, 720, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawPaint(Paint().apply { shader = LinearGradient(0f, 0f, 540f, 720f, a, b, Shader.TileMode.CLAMP) })
        canvas.drawCircle(270f, 360f, 90f + (seed % 4) * 25f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = AColor.argb(110, 255, 255, 255) })
        return FlareImage.encode(bitmap)
    }
}
