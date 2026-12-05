package org.yapmessenger.app

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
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
internal val Violet = Color(0xFFA06CF5)
internal val BlueGlow = Color(0xFF78A4FF)
internal val LimeBright = Color(0xFFD8FF63)
internal val LimeEdge = Color(0xFFB6F21F)

// Dark surface steps, from deepest to most raised. Cards and the sign-in sheet use these instead of loose hex values.
internal val SurfaceDeep = Color(0xFF0A0D15)
internal val SurfaceMid = Color(0xFF10141E)
internal val SurfaceRaised = Color(0xFF151A26)

/** The corner radii the app uses. No pills: capsule shapes are only for sheet handles, dots and bars (CircleShape). */
internal object YapShapes {
    val XSmall = RoundedCornerShape(8.dp)
    val Small = RoundedCornerShape(12.dp)
    val Medium = RoundedCornerShape(16.dp)
    val Large = RoundedCornerShape(24.dp)
    val Sheet = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
}

/** Sizes that are not text styles: emoji glyphs, which are content rather than copy. */
internal object YapType {
    val Emoji = 24.sp
}

@Immutable
internal data class YapSheetColors(
    val isDark: Boolean,
    val stageInk: Color,
    val stageCard: Color,
    val stageBorder: Color,
    val stageText: Color,
    val stageMuted: Color,
    val sheetBg: Color,
    val sheetSurface: Color,
    val sheetInk: Color,
    val sheetMuted: Color,
    val sheetHandle: Color,
    val sheetDivider: Color,
    val sheetBorder: Color,
    val sheetDanger: Color,
    val sheetCobalt: Color,
    val pillActiveBg: Color,
    val pillActiveText: Color,
    val onPillActive: Color,
    val pillIdleBg: Color,
    val pillIdleText: Color,
    val outgoingText: Color,
    val outgoingBorder: Color,
    val cobaltSoft: Color,
    val fileBorder: Color
)

private val LightYapSheetColors = YapSheetColors(
    isDark = false,
    stageInk = Ink,
    stageCard = Surface,
    stageBorder = Surface2,
    stageText = White,
    stageMuted = Soft,
    sheetBg = Color(0xFFFFFFFF),
    sheetSurface = Color(0xFFF1F3F6),
    sheetInk = Color(0xFF0E1118),
    sheetMuted = Color(0xFF5D6470),
    sheetHandle = Color(0xFFD6DAE2),
    sheetDivider = Color(0xFFEBEEF3),
    sheetBorder = Color(0xFFE3E7EE),
    sheetDanger = Color(0xFFC63A1B),
    sheetCobalt = Color(0xFF243BE0),
    pillActiveBg = Color(0xFFD8FAD0),
    pillActiveText = Color(0xFF10491B),
    onPillActive = White,
    pillIdleBg = Color(0xFFF0F2F5),
    pillIdleText = Color(0xFF5A606B),
    outgoingText = Ink,
    outgoingBorder = Color(0xFFB5EC1F),
    cobaltSoft = Color(0xFFEEF1FF),
    fileBorder = Blue.copy(alpha = 0.22f)
)

private val DarkYapSheetColors = YapSheetColors(
    isDark = true,
    stageInk = Ink,
    stageCard = Surface,
    stageBorder = Surface2,
    stageText = White,
    stageMuted = Soft,
    sheetBg = Color(0xFF10141F),
    sheetSurface = Color(0xFF1A2030),
    sheetInk = White,
    sheetMuted = Soft,
    sheetHandle = Color(0xFF333D54),
    sheetDivider = Color(0xFF1E2536),
    sheetBorder = Color(0xFF222A3D),
    sheetDanger = Coral,
    sheetCobalt = NetLink,
    pillActiveBg = Color(0xFF1D3012),
    pillActiveText = Lime,
    onPillActive = Ink,
    pillIdleBg = Color(0xFF1A2030),
    pillIdleText = Soft,
    outgoingText = Ink,
    outgoingBorder = Color(0xFFB5EC1F),
    cobaltSoft = Color(0xFF18224A),
    fileBorder = NetLink.copy(alpha = 0.35f)
)

internal val LocalYapSheetColors = staticCompositionLocalOf { LightYapSheetColors }

internal object YapSheetPalette {
    val IsDark: Boolean @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.isDark
    val StageInk: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.stageInk
    val StageCard: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.stageCard
    val StageBorder: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.stageBorder
    val StageText: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.stageText
    val StageMuted: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.stageMuted

    val SheetWhite: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetBg
    val SheetSurface: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetSurface
    val SheetInk: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetInk
    val SheetMuted: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetMuted
    val SheetHandle: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetHandle
    val SheetDivider: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetDivider
    val SheetBorder: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetBorder

    val SheetDanger: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetDanger
    val SheetCobalt: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.sheetCobalt

    val PillActiveBg: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.pillActiveBg
    val PillActiveText: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.pillActiveText
    val OnPillActive: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.onPillActive
    val PillIdleBg: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.pillIdleBg
    val PillIdleText: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.pillIdleText

    val OutgoingText: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.outgoingText
    val OutgoingBorder: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.outgoingBorder
    val CobaltSoft: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.cobaltSoft
    val FileBorder: Color @Composable @ReadOnlyComposable get() = LocalYapSheetColors.current.fileBorder
}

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
internal fun YapTheme(darkTheme: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val sheetColors = if (darkTheme) DarkYapSheetColors else LightYapSheetColors
    CompositionLocalProvider(LocalYapSheetColors provides sheetColors) {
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
            // One scale: 32 / 28 headings, 22 / 17 titles, 16 / 14 / 13 body, 14 / 12 / 11 labels. Weights step Normal, Medium, SemiBold, Bold.
            typography = Typography(
                headlineLarge = TextStyle(fontSize = 32.sp, lineHeight = 38.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp),
                headlineMedium = TextStyle(fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.2).sp),
                titleLarge = TextStyle(fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold),
                titleMedium = TextStyle(fontSize = 17.sp, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
                bodyLarge = TextStyle(fontSize = 16.sp, lineHeight = 24.sp),
                bodyMedium = TextStyle(fontSize = 14.sp, lineHeight = 21.sp),
                bodySmall = TextStyle(fontSize = 13.sp, lineHeight = 19.sp),
                titleSmall = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.1.sp),
                labelLarge = TextStyle(fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.1.sp),
                labelMedium = TextStyle(fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium),
                labelSmall = TextStyle(fontSize = 11.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium, letterSpacing = 0.5.sp)
            ).withFont(YapFont),
            content = content
        )
    }
}
