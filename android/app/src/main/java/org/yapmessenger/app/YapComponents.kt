package org.yapmessenger.app

import androidx.compose.foundation.Canvas
import androidx.compose.ui.platform.testTag
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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

/** Raised, softly lit surface used for cards and bubbles. */
internal fun Modifier.yapSurface(shape: Shape): Modifier = this.clip(shape)
    .background(Brush.verticalGradient(listOf(Color(0xFF151A26), Color(0xFF10141E))), shape)
    .border(1.dp, Surface2, shape)

internal fun Modifier.yapCard(radius: Dp = 18.dp): Modifier = yapSurface(RoundedCornerShape(radius))

internal val LimeBrush = Brush.linearGradient(listOf(Color(0xFFD8FF63), Color(0xFFB6F21F)))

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
internal fun PageHeader(title: String, back: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(start = 12.dp, end = 24.dp, top = 16.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = White) }
        Spacer(Modifier.width(8.dp))
        Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = White)
    }
}

@Composable
internal fun InfoNote(text: String, modifier: Modifier = Modifier, accent: Color = Soft) {
    Row(modifier.fillMaxWidth().yapCard(14.dp).padding(14.dp), verticalAlignment = Alignment.Top) {
        Icon(Icons.Default.Info, null, tint = accent, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(10.dp))
        Text(text, style = MaterialTheme.typography.bodySmall, color = Soft)
    }
}

@Composable
internal fun DetailRow(title: String, subtitle: String, icon: ImageVector, onClick: (() -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().yapCard(16.dp)
        .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, tint = White, modifier = Modifier.size(25.dp))
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = White)
            if (subtitle.isNotEmpty()) Text(subtitle, style = MaterialTheme.typography.bodySmall, color = Soft)
        }
        if (onClick != null) { Spacer(Modifier.width(8.dp)); Icon(Icons.Default.ChevronRight, null, tint = Soft) }
    }
}

@Composable
internal fun LimeAction(title: String, subtitle: String, icon: ImageVector, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(LimeBrush).clickable(role = Role.Button, onClick = onClick).padding(18.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(56.dp).background(Ink, RoundedCornerShape(14.dp)), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = Lime, modifier = Modifier.size(30.dp))
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Ink)
            Text(subtitle, style = MaterialTheme.typography.bodySmall, color = Ink.copy(alpha = .8f))
        }
        Icon(Icons.Default.ChevronRight, null, tint = Ink)
    }
}

@Composable
internal fun YapNavigation(screen: String, navigate: (String) -> Unit) {
    Column {
        HorizontalDivider(color = Surface2)
        Row(Modifier.fillMaxWidth().background(Color(0xFF0A0D15))) {
            listOf(Triple("chats", "Chats", Icons.Outlined.ChatBubbleOutline), Triple("network", "Network", Icons.Outlined.DeviceHub),
                Triple("settings", "Settings", Icons.Outlined.Settings)).forEach { (key, title, icon) ->
                val selected = key == screen
                Column(Modifier.weight(1f).heightIn(min = 64.dp).selectable(selected, role = Role.Tab, onClick = { navigate(key) }),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.width(36.dp).height(3.dp).background(if (selected) Lime else Color.Transparent, RoundedCornerShape(bottomStart = 3.dp, bottomEnd = 3.dp)))
                    Spacer(Modifier.height(8.dp))
                    Icon(icon, null, tint = if (selected) Lime else Soft, modifier = Modifier.size(24.dp))
                    Spacer(Modifier.height(3.dp))
                    Text(title, style = MaterialTheme.typography.labelMedium, color = if (selected) Lime else Soft)
                }
            }
        }
    }
}

/** A lime circle holding an icon: the marker used on settings and permission rows. */
@Composable
internal fun IconBadge(icon: ImageVector, size: Dp = 48.dp) {
    Box(Modifier.size(size).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
        Icon(icon, null, tint = Ink, modifier = Modifier.size(size * .54f))
    }
}

/** A card row with a lime icon, a title and a line of detail. Tappable when [onClick] is given. */
@Composable
internal fun ActionRow(title: String, subtitle: String, icon: ImageVector, onClick: (() -> Unit)? = null, trailing: @Composable (() -> Unit)? = null) {
    Row(Modifier.fillMaxWidth().yapCard(20.dp)
        .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
        .heightIn(min = 72.dp).padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
        IconBadge(icon)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = White)
            if (subtitle.isNotEmpty()) Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = Soft)
        }
        if (trailing != null) { Spacer(Modifier.width(8.dp)); trailing() }
        else if (onClick != null) { Spacer(Modifier.width(8.dp)); Icon(Icons.Default.ChevronRight, null, tint = Soft, modifier = Modifier.size(20.dp)) }
    }
}

/** A quiet text-only row in a card, for secondary actions such as "Advanced". */
@Composable
internal fun ToggleRow(label: String, onClick: () -> Unit, open: Boolean) {
    Row(Modifier.fillMaxWidth().yapCard(16.dp).clickable(role = Role.Button, onClick = onClick).heightIn(min = 56.dp).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Text(label, color = White, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        Icon(if (open) Icons.Default.ExpandLess else Icons.Default.ChevronRight, null, tint = Soft)
    }
}

/** Open, box-free row matching ProfileScreen and ChatsScreen. */
@Composable
internal fun OpenRow(
    title: String,
    subtitle: String,
    icon: ImageVector,
    onClick: (() -> Unit)? = null,
    iconTint: Color = Lime,
    titleColor: Color = White,
    trailing: @Composable (() -> Unit)? = null
) {
    Row(
        Modifier.fillMaxWidth()
            .then(if (onClick != null) Modifier.clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = 72.dp)
            .padding(vertical = 18.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Icon(icon, null, tint = iconTint, modifier = Modifier.size(24.dp))
        Spacer(Modifier.width(18.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = titleColor)
            if (subtitle.isNotEmpty()) Text(subtitle, style = MaterialTheme.typography.bodySmall, color = Soft)
        }
        if (trailing != null) {
            Spacer(Modifier.width(12.dp))
            trailing()
        } else if (onClick != null) {
            Spacer(Modifier.width(8.dp))
            Icon(Icons.Default.ChevronRight, null, tint = Soft, modifier = Modifier.size(20.dp))
        }
    }
}

/** Open inline callout without card chrome. */
@Composable
internal fun InlineNote(text: String, modifier: Modifier = Modifier, accent: Color = Soft) {
    Row(modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.Top) {
        Icon(Icons.Outlined.Info, null, tint = accent, modifier = Modifier.padding(top = 2.dp).size(18.dp))
        Spacer(Modifier.width(10.dp))
        Text(text, style = MaterialTheme.typography.bodySmall, color = if (accent == Coral) White.copy(alpha = 0.9f) else Soft)
    }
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
    rise: Boolean = false,
    content: @Composable () -> Unit
) {
    Surface(
        // With [rise] the sheet springs up from the bottom as its screen opens, like a chat (see riseFromBottom).
        modifier = modifier.fillMaxSize().then(if (rise) Modifier.riseFromBottom() else Modifier),
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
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
                            .clip(RoundedCornerShape(50))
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
                    .clip(RoundedCornerShape(12.dp))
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
                style = MaterialTheme.typography.titleSmall,
                fontSize = 15.5.sp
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
        shape = RoundedCornerShape(16.dp),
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
        shape = RoundedCornerShape(16.dp),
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
            .clip(RoundedCornerShape(14.dp))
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
                .clip(RoundedCornerShape(16.dp))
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
                textStyle = TextStyle(color = YapSheetPalette.SheetInk, fontSize = 15.sp, fontFamily = YapFont),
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
            boundsTransform = { _, _ -> androidx.compose.animation.core.spring(dampingRatio = 0.82f, stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow) }
        )
    }
}

/** A sheet that springs up from the bottom when its screen opens and drops away when it closes. */
@Composable
internal fun Modifier.riseFromBottom(): Modifier {
    val screen = LocalScreenAnimation.current ?: return this
    return with(screen) {
        this@riseFromBottom.animateEnterExit(
            enter = androidx.compose.animation.slideInVertically(
                androidx.compose.animation.core.spring(dampingRatio = 0.84f, stiffness = androidx.compose.animation.core.Spring.StiffnessMediumLow)
            ) { it },
            exit = androidx.compose.animation.slideOutVertically(
                androidx.compose.animation.core.tween(240, easing = androidx.compose.animation.core.FastOutLinearInEasing)
            ) { it }
        )
    }
}
