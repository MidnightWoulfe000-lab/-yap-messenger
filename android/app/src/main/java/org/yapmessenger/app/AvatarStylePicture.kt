package org.yapmessenger.app

import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection

/** The side, in pixels, of the picture made from an avatar style for friends. */
internal const val StylePictureSize = 512

/**
 * What decides how the avatar looks. A new picture is needed only when this changes: the made avatar
 * (its string already holds every choice) and the colour or, for "Initials", the colour and the letters.
 * A made avatar does not show the name.
 */
internal fun avatarStyleKey(name: String, colour: Int, avatar: AvatarSpec?): String =
    if (avatar != null) "${avatar.sanitised().encode()}:$colour" else "i:$colour:${avatarInitials(name)}"

/** What this phone knows about the picture friends currently get. */
internal data class SentPicture(
    /** There is a profile picture in the encrypted store (a photo, or one made from the style). */
    val present: Boolean,
    /** That picture was made from the avatar style rather than chosen by the person. */
    val fromStyle: Boolean,
    /** The [avatarStyleKey] the picture was made from; empty if unknown. */
    val styleKey: String
)

/**
 * Whether the picture made from the avatar style should be sent now. A real photo always wins;
 * otherwise the style picture is sent unless the one already sent matches the current style.
 */
internal fun shouldSendStylePicture(sent: SentPicture, currentKey: String): Boolean = when {
    sent.present && !sent.fromStyle -> false
    sent.present && sent.styleKey == currentKey -> false
    else -> true
}

/** Draws the avatar exactly as [YapAvatar] does for a person, filling the whole drawing area. */
internal fun DrawScope.drawAvatarStyle(name: String, colour: Int, avatar: AvatarSpec?) {
    if (avatar != null) {
        drawAvatar(avatar)
        return
    }
    val accent = avatarColour(colour)
    val ink = avatarInk(accent)
    drawRect(avatarBrush(accent))
    val u = size.minDimension
    val initials = avatarInitials(name)
    if (initials.isEmpty()) {
        // No name yet: the phone symbol the app shows, drawn as a simple outline.
        drawRoundRect(ink, Offset(0.36f * u, 0.27f * u), Size(0.28f * u, 0.46f * u), CornerRadius(0.04f * u, 0.04f * u), style = Stroke(0.035f * u))
        return
    }
    drawIntoCanvas { canvas ->
        val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
            color = ink.toArgb()
            textSize = u * 0.4f
            typeface = android.graphics.Typeface.create(android.graphics.Typeface.DEFAULT, android.graphics.Typeface.BOLD)
            textAlign = android.graphics.Paint.Align.CENTER
        }
        canvas.nativeCanvas.drawText(initials, size.width / 2f, size.height / 2f - (paint.ascent() + paint.descent()) / 2f, paint)
    }
}

/**
 * Draws the avatar into a [StylePictureSize] square and compresses it as a JPEG within the
 * same size limit as a chosen photo. Pure drawing, so it is safe to call off the main thread.
 */
internal fun renderAvatarStyleJpeg(name: String, colour: Int, avatar: AvatarSpec?): ByteArray {
    val image = ImageBitmap(StylePictureSize, StylePictureSize)
    CanvasDrawScope().draw(Density(1f), LayoutDirection.Ltr, Canvas(image), Size(StylePictureSize.toFloat(), StylePictureSize.toFloat())) {
        drawAvatarStyle(name, colour, avatar)
    }
    return encodeUnderLimit(image.asAndroidBitmap())
}

/** A small picture of a sample avatar, for the made-up people in previews. */
internal fun sampleAvatarPhoto(index: Int, side: Int = 160): ImageBitmap {
    val image = ImageBitmap(side, side)
    CanvasDrawScope().draw(Density(1f), LayoutDirection.Ltr, Canvas(image), Size(side.toFloat(), side.toFloat())) {
        drawAvatar(SampleAvatars[index.mod(SampleAvatars.size)])
    }
    return image
}
