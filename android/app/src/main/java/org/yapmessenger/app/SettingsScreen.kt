package org.yapmessenger.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp

@Composable
internal fun SettingsScreen(open: (String) -> Unit, back: () -> Unit, preview: (() -> Unit)? = null) {
    val rows = listOf(
        Triple("Network & connections", "Mesh and internet relay", Icons.Outlined.Hub),
        Triple("Privacy & identity", "Your fingerprint and contacts", Icons.Outlined.Key),
        Triple("Notifications", "Messages and groups", Icons.Outlined.NotificationsNone),
        Triple("Appearance", "Theme, text and motion", Icons.Outlined.Contrast),
        Triple("App lock", "Fingerprint, face or phone PIN to open Yap", Icons.Outlined.Lock),
        Triple("Enhanced security", "Hide your real name in groups", Icons.Outlined.VisibilityOff),
        Triple("Data & storage", "History and storage", Icons.Outlined.DataUsage),
        Triple("About Yap", "Version ${BuildConfig.VERSION_NAME}", Icons.Outlined.Info)
    )
    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(200.dp)
                .background(Brush.verticalGradient(listOf(Lime.copy(alpha = 0.08f), Color.Transparent)))
        )
        Column(Modifier.fillMaxSize()) {
            PageHeader("Settings", back)
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp)) {
                Spacer(Modifier.height(6.dp))
                rows.forEachIndexed { index, (title, subtitle, icon) ->
                    OpenRow(title, subtitle, icon, onClick = { open(title) }, iconTint = Soft)
                    if (index < rows.lastIndex) HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                }
                if (BuildConfig.DEBUG && preview != null) {
                    HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                    OpenRow("Preview the full design", "Sample data only, nothing is sent", Icons.Outlined.Science, onClick = preview, iconTint = Soft)
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
internal fun PreferenceScreen(page: String, preview: Boolean, reduceMotion: Boolean, onReduceMotion: (Boolean) -> Unit,
    back: () -> Unit, network: () -> Unit,
    appLockEnabled: Boolean = false, appLockUnavailable: String? = null, onAppLock: (Boolean) -> Unit = {},
    hideNames: Boolean = false, onHideNames: (Boolean) -> Unit = {},
    messageAlerts: Boolean = true, onMessageAlerts: (Boolean) -> Unit = {}, joinAlerts: Boolean = true, onJoinAlerts: (Boolean) -> Unit = {},
    showText: Boolean = false, onShowText: (Boolean) -> Unit = {}) {
    Column(Modifier.fillMaxSize().background(Ink)) {
        PageHeader(page, back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            when (page) {
                "Network & connections" -> {
                    OpenRow("Connections", "Nearby messaging and its status", Icons.Outlined.Hub, network)
                }
                "Privacy & identity" -> InlineNote("Sample page in the design preview. Your real privacy and identity settings are in Settings when the preview is closed.")
                "Notifications" -> {
                    if (!preview) {
                        OpenRow("Messages", if (messageAlerts) "On" else "Off", Icons.Outlined.NotificationsNone, trailing = {
                            Switch(checked = messageAlerts, onCheckedChange = onMessageAlerts, modifier = Modifier.semantics { contentDescription = "Message notifications" })
                        })
                        HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                        OpenRow("Group join requests", if (joinAlerts) "On" else "Off", Icons.Outlined.NotificationsNone, trailing = {
                            Switch(checked = joinAlerts, onCheckedChange = onJoinAlerts, modifier = Modifier.semantics { contentDescription = "Group join request notifications" })
                        })
                        HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                        OpenRow("Show message text in notifications", if (showText) "On" else "Off", Icons.Outlined.NotificationsNone, trailing = {
                            Switch(checked = showText, onCheckedChange = onShowText, modifier = Modifier.semantics { contentDescription = "Show message text in notifications" })
                        })
                        HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                    }
                    InlineNote("Each chat has its own notification, titled with the friend's or group's name. Muted chats stay silent. Message text is hidden unless you turn on \"Show message text\"; then notifications show the last message (and the sender in groups) and you can reply from them. Android may ask for permission to show notifications.")
                }
                "Appearance" -> {
                    OpenRow("Reduce motion", "Keep the network fabric still", Icons.Outlined.Animation, trailing = {
                        Switch(checked = reduceMotion, onCheckedChange = onReduceMotion, modifier = Modifier.semantics { contentDescription = "Reduce motion" })
                    })
                    HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                    InlineNote("Yap also honours Android's Remove animations setting. Text follows your system font size.")
                }
                "App lock" -> {
                    OpenRow("App lock", if (appLockUnavailable == null) "Off by default" else "Not available on this phone", Icons.Outlined.Lock, trailing = {
                        Switch(checked = appLockEnabled, onCheckedChange = onAppLock, enabled = appLockUnavailable == null,
                            modifier = Modifier.semantics { contentDescription = "App lock" })
                    })
                    HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                    InlineNote(AppLockExplanation)
                    if (appLockUnavailable != null) InlineNote(appLockUnavailable, accent = Coral)
                }
                "Enhanced security" -> {
                    OpenRow("Hide my real name in groups", if (hideNames) "On" else "Off by default", Icons.Outlined.VisibilityOff, trailing = {
                        Switch(checked = hideNames, onCheckedChange = onHideNames, modifier = Modifier.semantics { contentDescription = "Hide my real name in groups" })
                    })
                    HorizontalDivider(color = Surface2.copy(alpha = 0.5f))
                    InlineNote(HideNamesExplanation)
                }
                "Data & storage" -> InlineNote("Sample page in the design preview. Real history cannot be changed from here.")
                else -> AboutContent(licences = null)
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun SettingsScreenPreview() {
    YapTheme {
        SettingsScreen(
            open = {},
            back = {}
        )
    }
}

internal const val HideNamesExplanation =
    "While this is on, joining or creating a group asks for \u201CYour name in this group\u201D, filled in with a random friendly name you can change. " +
    "Each group gets its own name, so groups cannot tell you are the same person. Your profile photo is not sent to groups. " +
    "Friends you have paired with still see your real name, because they got it when you paired. " +
    "While this is off, your screen name and photo are used."
