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
import androidx.compose.ui.Modifier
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
    onShowText: (Boolean) -> Unit = {}
) {
    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        Column(Modifier.fillMaxSize()) {
            YapSheetStageHeader("Settings", back)
            YapSheetSurface {
                Column(
                    Modifier
                        .fillMaxSize()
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
