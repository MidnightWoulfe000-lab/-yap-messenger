package org.yapmessenger.app

import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal val Ink = Color(0xFF06080E)
internal val Surface = Color(0xFF121620)
internal val Surface2 = Color(0xFF212839)
internal val Lime = Color(0xFFC7FF3C)
internal val Blue = Color(0xFF314CFF)
internal val Coral = Color(0xFFFF7958)
internal val Soft = Color(0xFFA8B2C7)
internal val White = Color(0xFFF7F8FF)
internal val NetLink = Color(0xFF6F86FF)

internal object YapSpacing {
    val gutter = 24.dp
    val gap = 12.dp
    val touchTarget = 48.dp
}

/** Outfit (SIL OFL, docs/licences/outfit-OFL.txt): one variable font, so every weight below comes from a single file. */
@OptIn(ExperimentalTextApi::class)
internal val YapFont = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { w ->
        Font(R.font.outfit, w, variationSettings = FontVariation.Settings(FontVariation.weight(w.weight)))
    }
)

/** Applies [YapFont] to every style, including the ones the app does not set itself. */
private fun Typography.withFont(font: FontFamily) = copy(
    displayLarge = displayLarge.copy(fontFamily = font), displayMedium = displayMedium.copy(fontFamily = font), displaySmall = displaySmall.copy(fontFamily = font),
    headlineLarge = headlineLarge.copy(fontFamily = font), headlineMedium = headlineMedium.copy(fontFamily = font), headlineSmall = headlineSmall.copy(fontFamily = font),
    titleLarge = titleLarge.copy(fontFamily = font), titleMedium = titleMedium.copy(fontFamily = font), titleSmall = titleSmall.copy(fontFamily = font),
    bodyLarge = bodyLarge.copy(fontFamily = font), bodyMedium = bodyMedium.copy(fontFamily = font), bodySmall = bodySmall.copy(fontFamily = font),
    labelLarge = labelLarge.copy(fontFamily = font), labelMedium = labelMedium.copy(fontFamily = font), labelSmall = labelSmall.copy(fontFamily = font)
)

@Composable
internal fun YapTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Lime, onPrimary = Ink,
            secondary = Blue, onSecondary = White,
            secondaryContainer = Blue, onSecondaryContainer = White,
            tertiary = Coral, onTertiary = Ink,
            background = Ink, onBackground = White,
            surface = Surface, onSurface = White,
            surfaceVariant = Surface2, onSurfaceVariant = Soft,
            error = Coral, onError = Ink
        ),
        // One scale: 32 / 28 headings, 22 / 17 titles, 16 / 14 / 13 body, 12 labels. Weights step Normal, Medium, SemiBold, Bold.
        typography = Typography(
            headlineLarge = TextStyle(fontSize = 32.sp, lineHeight = 38.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp),
            headlineMedium = TextStyle(fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.2).sp),
            titleLarge = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold),
            titleMedium = TextStyle(fontSize = 17.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
            bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 24.sp),
            bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 21.sp),
            bodySmall = TextStyle(fontSize = 13.sp, lineHeight = 19.sp),
            labelMedium = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium)
        ).withFont(YapFont),
        content = content
    )
}
