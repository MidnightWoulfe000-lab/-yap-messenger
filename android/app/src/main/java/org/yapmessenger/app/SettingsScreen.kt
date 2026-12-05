package org.yapmessenger.app

import android.content.res.Configuration
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.animate
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.material.icons.outlined.QrCodeScanner
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Velocity
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import kotlin.math.roundToInt
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp

@Composable
internal fun SettingsScreen(
    open: (String) -> Unit,
    back: () -> Unit,
    preview: (() -> Unit)? = null,
    inPreview: Boolean = false,
    darkMode: Boolean = isSystemInDarkTheme(),
    onDarkMode: (Boolean) -> Unit = {},
    reduceMotion: Boolean = false,
    onReduceMotion: (Boolean) -> Unit = {},
    appLockEnabled: Boolean = false,
    appLockUnavailable: String? = null,
    onAppLock: (Boolean) -> Unit = {},
    hideNames: Boolean = false,
    onHideNames: (Boolean) -> Unit = {},
    messageAlerts: Boolean = true,
    onMessageAlerts: (Boolean) -> Unit = {},
    joinAlerts: Boolean = true,
    onJoinAlerts: (Boolean) -> Unit = {},
    showText: Boolean = false,
    onShowText: (Boolean) -> Unit = {},
    myName: String = "",
    myColour: Color = Lime,
    myPhoto: ImageBitmap? = null,
    myAvatar: AvatarSpec? = null,
    openProfile: () -> Unit = {},
    /** Opens Add a friend: from the pull-down panel and a screen-reader action. Null means no pull-down. */
    addFriend: (() -> Unit)? = null
) {
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val canAdd = addFriend != null
    val maxPull = with(density) { 120.dp.toPx() }
    val trigger = with(density) { 84.dp.toPx() }
    var pull by remember { mutableFloatStateOf(0f) }
    val addNow by rememberUpdatedState(addFriend)
    val motion = yapMotionAllowed()
    // Let go: the sheet springs back (the app's one spring); past the trigger point it opens Add a friend.
    fun release() {
        val fire = pull >= trigger
        scope.launch { if (motion) animate(pull, 0f, animationSpec = YapMotion.sheetSpring()) { v, _ -> pull = v } else pull = 0f }
        if (fire) addNow?.invoke()
    }
    val connection = remember(maxPull) {
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || pull <= 0f || available.y >= 0f) return Offset.Zero
                val used = maxOf(available.y, -pull)
                pull += used
                return Offset(0f, used)
            }
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y <= 0f || !canAdd) return Offset.Zero
                pull = minOf(maxPull, pull + available.y * 0.6f)
                return Offset(0f, available.y)
            }
            override suspend fun onPreFling(available: Velocity): Velocity {
                if (pull <= 0f) return Velocity.Zero
                release()
                return available
            }
        }
    }
    val reveal = (pull / trigger).coerceIn(0f, 1f)
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Settings", back)
        Column(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 22.dp)
                .padding(bottom = 16.dp)
                .clip(YapShapes.Medium)
                .clickable(onClickLabel = "Edit your profile", role = Role.Button, onClick = openProfile)
                .semantics {
                    if (canAdd) customActions = listOf(CustomAccessibilityAction("Add a friend") { addNow?.invoke(); true })
                }
                .padding(vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            YapAvatar(myName, size = 112, tint = myColour, photo = myPhoto, avatar = myAvatar)
            Spacer(Modifier.height(14.dp))
            Text(myName.ifEmpty { "No name set" }, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center,
                color = if (myName.isEmpty()) YapSheetPalette.StageMuted else YapSheetPalette.StageText, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.height(4.dp))
            Text("Tap to edit profile", style = MaterialTheme.typography.bodyMedium, color = YapSheetPalette.StageMuted)
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            // Between the profile and the sheet, shown while the sheet is pulled down.
            if (canAdd) Box(Modifier.fillMaxWidth().padding(top = 14.dp), contentAlignment = Alignment.TopCenter) {
                Row(
                    Modifier.alpha(reveal).clip(YapShapes.Medium).background(Lime)
                        .clickable(role = Role.Button) { addFriend?.invoke() }
                        .padding(horizontal = 22.dp, vertical = 14.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.QrCodeScanner, contentDescription = null, tint = Ink, modifier = Modifier.size(22.dp))
                    Spacer(Modifier.width(10.dp))
                    Text("Add a friend", color = Ink, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
                }
            }
            YapSheetSurface(Modifier.offset { IntOffset(0, pull.roundToInt()) }, showHandle = false) {
                Column(Modifier.fillMaxSize()) {
                    // Pull handle: drag it down as well as the list.
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .draggable(
                                orientation = Orientation.Vertical,
                                enabled = canAdd,
                                state = rememberDraggableState { d -> if (d > 0f || pull > 0f) pull = (pull + d * 0.6f).coerceIn(0f, maxPull) },
                                onDragStopped = { release() }
                            )
                            .padding(top = 12.dp, bottom = 10.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Box(Modifier.width(38.dp).height(4.dp).clip(CircleShape).background(YapSheetPalette.SheetHandle))
                    }
                Column(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .nestedScroll(connection)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 22.dp)
                        .padding(bottom = 28.dp)
                ) {
                    YapSheetSectionLabel("Privacy & security")
                    Spacer(Modifier.height(4.dp))
                    YapSheetSwitchRow(
                        title = "App lock",
                        subtitle = if (appLockUnavailable == null) "Fingerprint, face or phone PIN to open Yap" else "Not available on this phone",
                        icon = Icons.Outlined.Lock,
                        checked = appLockEnabled,
                        enabled = appLockUnavailable == null,
                        switchModifier = Modifier.semantics { contentDescription = "App lock" },
                        onCheckedChange = onAppLock
                    )
                    if (appLockUnavailable != null) {
                        YapSheetInfoBanner(appLockUnavailable, danger = true, modifier = Modifier.padding(bottom = 8.dp))
                    }
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetSwitchRow(
                        title = "Hide my real name in groups",
                        subtitle = "Pick a fresh alias for each group instead of your profile",
                        icon = Icons.Outlined.VisibilityOff,
                        checked = hideNames,
                        switchModifier = Modifier.semantics { contentDescription = "Hide my real name in groups" },
                        onCheckedChange = onHideNames
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetActionRow(
                        title = "Privacy & identity",
                        subtitle = "Your fingerprint and contacts",
                        icon = Icons.Outlined.Key,
                        onClick = { open("Privacy & identity") }
                    )

                    if (!inPreview) {
                        Spacer(Modifier.height(16.dp))
                        YapSheetSectionLabel("Notifications")
                        Spacer(Modifier.height(4.dp))
                        YapSheetSwitchRow(
                            title = "Message notifications",
                            subtitle = "Alert when new messages arrive",
                            icon = Icons.Outlined.NotificationsNone,
                            checked = messageAlerts,
                            switchModifier = Modifier.semantics { contentDescription = "Message notifications" },
                            onCheckedChange = onMessageAlerts
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetSwitchRow(
                            title = "Show message text in notifications",
                            subtitle = "Hidden by default on lock screen & notifications",
                            checked = showText,
                            switchModifier = Modifier.semantics { contentDescription = "Show message text in notifications" },
                            onCheckedChange = onShowText
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetSwitchRow(
                            title = "Group join requests",
                            subtitle = "Notify when someone asks to join a group",
                            checked = joinAlerts,
                            switchModifier = Modifier.semantics { contentDescription = "Group join request notifications" },
                            onCheckedChange = onJoinAlerts
                        )
                    }

                    Spacer(Modifier.height(16.dp))
                    YapSheetSectionLabel("Mesh, appearance & storage")
                    Spacer(Modifier.height(4.dp))
                    YapSheetActionRow(
                        title = "Network & connections",
                        subtitle = "Mesh and internet relay",
                        icon = Icons.Outlined.Hub,
                        onClick = { open("Network & connections") }
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetSwitchRow(
                        title = "Dark mode",
                        subtitle = "Switch between bright and dark sheets",
                        icon = Icons.Outlined.DarkMode,
                        checked = darkMode,
                        switchModifier = Modifier.semantics { contentDescription = "Dark mode" },
                        onCheckedChange = onDarkMode
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetSwitchRow(
                        title = "Reduce motion",
                        subtitle = "Keep the network fabric still",
                        icon = Icons.Outlined.Animation,
                        checked = reduceMotion,
                        switchModifier = Modifier.semantics { contentDescription = "Reduce motion" },
                        onCheckedChange = onReduceMotion
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetActionRow(
                        title = "Data & storage",
                        subtitle = "History and storage",
                        icon = Icons.Outlined.DataUsage,
                        onClick = { open("Data & storage") }
                    )

                    Spacer(Modifier.height(16.dp))
                    YapSheetSectionLabel("About")
                    Spacer(Modifier.height(4.dp))
                    YapSheetActionRow(
                        title = "About Yap",
                        subtitle = "Version ${BuildConfig.VERSION_NAME}",
                        icon = Icons.Outlined.Info,
                        onClick = { open("About Yap") }
                    )
                    if (BuildConfig.DEBUG && preview != null) {
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetActionRow(
                            title = "Preview the full design",
                            subtitle = "Sample data only, nothing is sent",
                            icon = Icons.Outlined.Science,
                            onClick = preview
                        )
                    }
                }
                }
            }
        }
    }
}

@Composable
internal fun PreferenceScreen(
    page: String,
    preview: Boolean,
    reduceMotion: Boolean,
    onReduceMotion: (Boolean) -> Unit,
    back: () -> Unit,
    network: () -> Unit,
    appLockEnabled: Boolean = false,
    appLockUnavailable: String? = null,
    onAppLock: (Boolean) -> Unit = {},
    hideNames: Boolean = false,
    onHideNames: (Boolean) -> Unit = {},
    messageAlerts: Boolean = true,
    onMessageAlerts: (Boolean) -> Unit = {},
    joinAlerts: Boolean = true,
    onJoinAlerts: (Boolean) -> Unit = {},
    showText: Boolean = false,
    onShowText: (Boolean) -> Unit = {},
    darkMode: Boolean = isSystemInDarkTheme(),
    onDarkMode: (Boolean) -> Unit = {}
) {
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader(page, back)
        YapSheetSurface {
            Column(
                Modifier
                    .fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp)
                    .padding(bottom = 28.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                when (page) {
                    "Network & connections" -> {
                        YapSheetActionRow("Connections", "Nearby messaging and its status", Icons.Outlined.Hub, onClick = network)
                    }
                    "Privacy & identity" -> YapSheetInfoBanner("Sample page in the design preview. Your real privacy and identity settings are in Settings when the preview is closed.")
                    "Notifications" -> {
                        if (!preview) {
                            YapSheetSwitchRow(
                                title = "Messages",
                                subtitle = if (messageAlerts) "On" else "Off",
                                icon = Icons.Outlined.NotificationsNone,
                                checked = messageAlerts,
                                switchModifier = Modifier.semantics { contentDescription = "Message notifications" },
                                onCheckedChange = onMessageAlerts
                            )
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            YapSheetSwitchRow(
                                title = "Group join requests",
                                subtitle = if (joinAlerts) "On" else "Off",
                                icon = Icons.Outlined.NotificationsNone,
                                checked = joinAlerts,
                                switchModifier = Modifier.semantics { contentDescription = "Group join request notifications" },
                                onCheckedChange = onJoinAlerts
                            )
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            YapSheetSwitchRow(
                                title = "Show message text in notifications",
                                subtitle = if (showText) "On" else "Off",
                                icon = Icons.Outlined.NotificationsNone,
                                checked = showText,
                                switchModifier = Modifier.semantics { contentDescription = "Show message text in notifications" },
                                onCheckedChange = onShowText
                            )
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        }
                        YapSheetInfoBanner("Each chat has its own notification, titled with the friend's or group's name. Muted chats stay silent. Message text is hidden unless you turn on \"Show message text\"; then notifications show the last message (and the sender in groups) and you can reply from them. Android may ask for permission to show notifications.")
                    }
                    "Appearance" -> {
                        YapSheetSwitchRow(
                            title = "Dark mode",
                            subtitle = "Switch between bright and dark sheets",
                            icon = Icons.Outlined.DarkMode,
                            checked = darkMode,
                            switchModifier = Modifier.semantics { contentDescription = "Dark mode" },
                            onCheckedChange = onDarkMode
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetSwitchRow(
                            title = "Reduce motion",
                            subtitle = "Keep the network fabric still",
                            icon = Icons.Outlined.Animation,
                            checked = reduceMotion,
                            switchModifier = Modifier.semantics { contentDescription = "Reduce motion" },
                            onCheckedChange = onReduceMotion
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetInfoBanner("Yap also honours Android's Remove animations setting. Text follows your system font size.")
                    }
                    "App lock" -> {
                        YapSheetSwitchRow(
                            title = "App lock",
                            subtitle = if (appLockUnavailable == null) "Off by default" else "Not available on this phone",
                            icon = Icons.Outlined.Lock,
                            checked = appLockEnabled,
                            enabled = appLockUnavailable == null,
                            switchModifier = Modifier.semantics { contentDescription = "App lock" },
                            onCheckedChange = onAppLock
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetInfoBanner(AppLockExplanation)
                        if (appLockUnavailable != null) YapSheetInfoBanner(appLockUnavailable, danger = true)
                    }
                    "Enhanced security" -> {
                        YapSheetSwitchRow(
                            title = "Hide my real name in groups",
                            subtitle = if (hideNames) "On" else "Off by default",
                            icon = Icons.Outlined.VisibilityOff,
                            checked = hideNames,
                            switchModifier = Modifier.semantics { contentDescription = "Hide my real name in groups" },
                            onCheckedChange = onHideNames
                        )
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetInfoBanner(HideNamesExplanation)
                    }
                    "Data & storage" -> YapSheetInfoBanner("Sample page in the design preview. Real history cannot be changed from here.")
                    else -> AboutContent(licences = null)
                }
            }
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun SettingsScreenPreview() {
    YapTheme {
        SettingsScreen(
            open = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun PreferenceNotificationsPreview() {
    YapTheme {
        PreferenceScreen(
            page = "Notifications",
            preview = false,
            reduceMotion = false,
            onReduceMotion = {},
            back = {},
            network = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun PreferenceAppearancePreview() {
    YapTheme {
        PreferenceScreen(
            page = "Appearance",
            preview = false,
            reduceMotion = false,
            onReduceMotion = {},
            back = {},
            network = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun PreferenceAppLockPreview() {
    YapTheme {
        PreferenceScreen(
            page = "App lock",
            preview = false,
            reduceMotion = false,
            onReduceMotion = {},
            back = {},
            network = {},
            appLockEnabled = false,
            appLockUnavailable = null
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun PreferenceEnhancedSecurityPreview() {
    YapTheme {
        PreferenceScreen(
            page = "Enhanced security",
            preview = false,
            reduceMotion = false,
            onReduceMotion = {},
            back = {},
            network = {},
            hideNames = false
        )
    }
}

internal const val HideNamesExplanation =
    "While this is on, joining or creating a group asks for \u201CYour name in this group\u201D, filled in with a random friendly name you can change. " +
    "Each group gets its own name, so groups cannot tell you are the same person. Your profile photo is not sent to groups. " +
    "Friends you have paired with still see your real name, because they got it when you paired. " +
    "While this is off, your screen name and photo are used."
