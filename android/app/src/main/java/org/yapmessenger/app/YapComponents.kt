package org.yapmessenger.app

import androidx.compose.foundation.Canvas
import androidx.compose.ui.platform.testTag
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

internal fun messageTime(value: Long, zone: ZoneId = ZoneId.systemDefault()): String = if (value == 0L) "" else
    DateTimeFormatter.ofPattern("h:mm a", Locale.UK).withZone(zone).format(Instant.ofEpochMilli(value))

internal val LimeBrush = Brush.linearGradient(listOf(LimeBright, LimeEdge))

/** The Yap logo. Every screen uses this one composable, so a new logo is a single file swap. */
@Composable
internal fun Wordmark(height: Dp = 64.dp) {
    val logo = androidx.compose.ui.res.painterResource(R.drawable.yap_logo)
    val report = LocalLaunchTarget.current
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val placement = if (report == null) Modifier else Modifier.onGloballyPositioned { coordinates ->
        val area = coordinates.size
        val scale = minOf(area.width / logo.intrinsicSize.width, area.height / logo.intrinsicSize.height)
        val width = logo.intrinsicSize.width * scale
        val drawnHeight = logo.intrinsicSize.height * scale
        val origin = coordinates.positionInRoot()
        val x = origin.x + if (rtl) area.width - width else 0f
        val y = origin.y + (area.height - drawnHeight) / 2
        report(Rect(x, y, x + width, y + drawnHeight))
    }.alpha(0f)
    androidx.compose.foundation.Image(logo, contentDescription = "Yap", modifier = Modifier.height(height).then(placement),
        contentScale = androidx.compose.ui.layout.ContentScale.Fit, alignment = Alignment.CenterStart)
}

/** The avatar's background: a diagonal gradient from a lighter to a darker shade of the accent. */
internal fun avatarBrush(accent: Color): Brush =
    Brush.linearGradient(listOf(lerp(accent, Color.White, .3f), accent, lerp(accent, Color.Black, .25f)))

/** The colour drawn on top of the avatar background: dark on light accents, white on dark ones. */
internal fun avatarInk(accent: Color): Color = if (accent.luminance() > .45f) Ink else White

/** Up to two capital letters from a name, as shown in an "Initials" avatar. */
internal fun avatarInitials(name: String): String =
    name.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.take(2).joinToString("") { it.take(1) }.uppercase()

@Composable
internal fun YapAvatar(
    name: String = "",
    group: Boolean = false,
    size: Int = 52,
    tint: Color? = null,
    shape: Shape = CircleShape,
    photo: androidx.compose.ui.graphics.ImageBitmap? = null,
    avatar: AvatarSpec? = null
) {
    val accent = tint ?: if (group) Lime else if (name.startsWith("M") || name.startsWith("P")) Coral else Blue
    val onAccent = avatarInk(accent)
    Box(
        Modifier.size(size.dp).clip(shape).background(avatarBrush(accent), shape),
        contentAlignment = Alignment.Center
    ) {
        if (photo != null) {
            androidx.compose.foundation.Image(
                bitmap = photo,
                contentDescription = null,
                contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                modifier = Modifier.fillMaxSize().testTag("avatar-photo")
            )
        } else if (!group && avatar != null) {
            AvatarPicture(avatar, Modifier.fillMaxSize())
        } else if (group || name.isEmpty()) Icon(
            if (group) Icons.Outlined.Groups else Icons.Outlined.PhoneAndroid,
            null,
            tint = onAccent,
            modifier = Modifier.size((size * .5f).dp)
        ) else Text(
            avatarInitials(name),
            fontSize = (size * .4f).sp,
            fontWeight = FontWeight.Bold,
            color = onAccent
        )
    }
}

/** A made avatar, drawn with the same code as the picture sent to friends. Fills its box; the caller clips it. */
@Composable
internal fun AvatarPicture(avatar: AvatarSpec, modifier: Modifier = Modifier) {
    Canvas(modifier) { drawAvatar(avatar) }
}

@Composable
internal fun YapSheetStageHeader(
    title: String,
    back: (() -> Unit)? = null,
    trailing: @Composable () -> Unit = {}
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (back != null) {
            IconButton(onClick = back, modifier = Modifier.size(48.dp)) {
                Icon(
                    Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = "Back",
                    tint = YapSheetPalette.StageText
                )
            }
        } else {
            Spacer(Modifier.width(14.dp))
        }
        Text(
            text = title,
            color = YapSheetPalette.StageText,
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.weight(1f)
        )
        trailing()
    }
}

@Composable
internal fun YapSheetSurface(
    modifier: Modifier = Modifier,
    showHandle: Boolean = true,
    rise: Boolean = true,
    content: @Composable () -> Unit
) {
    Surface(
        // By default the sheet springs up from the bottom as its screen opens, like a chat (see riseFromBottom).
        modifier = modifier.fillMaxSize().then(if (rise) Modifier.riseFromBottom() else Modifier),
        shape = YapShapes.Sheet,
        // No outline: on phones with curved edges a side or bottom border sat right on the bezel.
        color = YapSheetPalette.SheetWhite
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            if (showHandle) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 12.dp, bottom = 10.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Box(
                        modifier = Modifier
                            .width(38.dp)
                            .height(4.dp)
                            .clip(CircleShape)
                            .background(YapSheetPalette.SheetHandle)
                    )
                }
            }
            content()
        }
    }
}

@Composable
internal fun YapSheetSectionLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text = text.uppercase(),
        color = YapSheetPalette.SheetMuted,
        style = MaterialTheme.typography.labelSmall,
        letterSpacing = 1.sp,
        fontWeight = FontWeight.SemiBold,
        modifier = modifier
    )
}

@Composable
internal fun YapSheetActionRow(
    title: String,
    subtitle: String = "",
    icon: ImageVector? = null,
    iconTint: Color = YapSheetPalette.SheetInk,
    titleColor: Color = YapSheetPalette.SheetInk,
    trailing: (@Composable () -> Unit)? = null,
    onClick: (() -> Unit)? = null
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (icon != null) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(YapShapes.Small)
                    .background(YapSheetPalette.SheetSurface),
                contentAlignment = Alignment.Center
            ) {
                Icon(icon, contentDescription = null, tint = iconTint, modifier = Modifier.size(20.dp))
            }
            Spacer(Modifier.width(14.dp))
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                text = title,
                color = titleColor,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = FontWeight.Medium
            )
            if (subtitle.isNotEmpty()) {
                Text(
                    text = subtitle,
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }
        if (trailing != null) {
            Spacer(Modifier.width(8.dp))
            trailing()
        } else if (onClick != null) {
            Spacer(Modifier.width(8.dp))
            Icon(
                Icons.Default.ChevronRight,
                contentDescription = null,
                tint = YapSheetPalette.SheetMuted,
                modifier = Modifier.size(20.dp)
            )
        }
    }
}

@Composable
internal fun YapSheetSwitchRow(
    title: String,
    subtitle: String = "",
    icon: ImageVector? = null,
    checked: Boolean,
    enabled: Boolean = true,
    switchModifier: Modifier = Modifier,
    onCheckedChange: (Boolean) -> Unit
) {
    YapSheetActionRow(
        title = title,
        subtitle = subtitle,
        icon = icon,
        onClick = if (enabled) ({ onCheckedChange(!checked) }) else null,
        trailing = {
            Switch(
                checked = checked,
                onCheckedChange = onCheckedChange,
                enabled = enabled,
                modifier = switchModifier,
                colors = SwitchDefaults.colors(
                    checkedThumbColor = Ink,
                    checkedTrackColor = Lime,
                    uncheckedThumbColor = YapSheetPalette.SheetMuted,
                    uncheckedTrackColor = YapSheetPalette.SheetSurface,
                    uncheckedBorderColor = YapSheetPalette.SheetHandle,
                    disabledCheckedThumbColor = Ink.copy(alpha = 0.6f),
                    disabledCheckedTrackColor = Lime.copy(alpha = 0.5f),
                    disabledUncheckedThumbColor = YapSheetPalette.SheetMuted.copy(alpha = 0.5f),
                    disabledUncheckedTrackColor = YapSheetPalette.SheetSurface,
                    disabledUncheckedBorderColor = YapSheetPalette.SheetHandle.copy(alpha = 0.5f)
                )
            )
        }
    )
}

@Composable
internal fun YapSheetPrimaryButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    enabled: Boolean = true
) {
    androidx.compose.material3.Button(
        onClick = onClick,
        enabled = enabled,
        shape = YapShapes.Medium,
        colors = ButtonDefaults.buttonColors(
            containerColor = Lime,
            contentColor = Ink,
            disabledContainerColor = YapSheetPalette.SheetSurface,
            disabledContentColor = YapSheetPalette.SheetMuted
        ),
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 54.dp)
    ) {
        if (icon != null) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(
            text = label,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.SemiBold
        )
    }
}

@Composable
internal fun YapSheetSecondaryButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    danger: Boolean = false
) {
    TextButton(
        onClick = onClick,
        shape = YapShapes.Medium,
        colors = ButtonDefaults.textButtonColors(
            contentColor = if (danger) YapSheetPalette.SheetDanger else YapSheetPalette.SheetMuted
        ),
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold
        )
    }
}

@Composable
internal fun YapSheetInfoBanner(
    text: String,
    modifier: Modifier = Modifier,
    icon: ImageVector = Icons.Outlined.Lock,
    danger: Boolean = false
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(YapShapes.Small)
            .background(if (danger) Coral.copy(alpha = 0.12f) else YapSheetPalette.SheetSurface)
            .padding(14.dp),
        verticalAlignment = Alignment.Top
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = if (danger) YapSheetPalette.SheetDanger else YapSheetPalette.SheetMuted,
            modifier = Modifier
                .padding(top = 1.dp)
                .size(18.dp)
        )
        Spacer(Modifier.width(10.dp))
        Text(
            text = text,
            color = if (danger) YapSheetPalette.SheetDanger else YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodySmall,
            textAlign = TextAlign.Start
        )
    }
}

@Composable
internal fun YapSheetField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String = "",
    modifier: Modifier = Modifier,
    singleLine: Boolean = true,
    maxLines: Int = 1
) {
    Column(modifier) {
        if (label.isNotEmpty()) {
            YapSheetSectionLabel(label)
            Spacer(Modifier.height(6.dp))
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 50.dp)
                .clip(YapShapes.Medium)
                .background(YapSheetPalette.SheetSurface)
                .padding(horizontal = 16.dp, vertical = 14.dp),
            contentAlignment = Alignment.CenterStart
        ) {
            if (value.isEmpty() && placeholder.isNotEmpty()) {
                Text(placeholder, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = singleLine,
                maxLines = maxLines,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = YapSheetPalette.SheetInk, fontFamily = YapFont),
                cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
                modifier = Modifier.fillMaxWidth()
            )
        }
    }
}


/** Set by YapApp while a screen change animates; null when motion is reduced, so nothing below animates. */
@OptIn(androidx.compose.animation.ExperimentalSharedTransitionApi::class)
internal val LocalSharedTransition = androidx.compose.runtime.compositionLocalOf<androidx.compose.animation.SharedTransitionScope?> { null }
internal val LocalScreenAnimation = androidx.compose.runtime.compositionLocalOf<androidx.compose.animation.AnimatedVisibilityScope?> { null }

/** A chat's avatar: the same key in the chat list and the chat header makes it fly between them. */
@OptIn(androidx.compose.animation.ExperimentalSharedTransitionApi::class)
@Composable
internal fun Modifier.sharedAvatar(chatId: String): Modifier {
    val shared = LocalSharedTransition.current ?: return this
    val screen = LocalScreenAnimation.current ?: return this
    return with(shared) {
        this@sharedAvatar.sharedElement(
            rememberSharedContentState("avatar-$chatId"), screen,
            boundsTransform = { _, _ -> YapMotion.sheetSpring() }
        )
    }
}
