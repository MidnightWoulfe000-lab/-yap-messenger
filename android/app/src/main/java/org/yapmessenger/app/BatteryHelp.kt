package org.yapmessenger.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BatteryChargingFull
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp

/** The one-time request to be left out of battery optimisation. Asked once, never repeated. */
internal object BatteryPrompt {
    private const val PREFS = "yap_battery"
    private const val ASKED = "asked"

    /** True only the first time, and only if the app is not already exempt. Records the answer either way. */
    fun shouldAsk(context: Context): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getBoolean(ASKED, false)) return false
        if (context.getSystemService(PowerManager::class.java)?.isIgnoringBatteryOptimizations(context.packageName) == true) {
            prefs.edit().putBoolean(ASKED, true).apply()
            return false
        }
        return true
    }

    /** Remember that we asked, whatever the person answers. */
    fun markAsked(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean(ASKED, true).apply()
    }

    fun request(context: Context) {
        markAsked(context)
        runCatching {
            context.startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BatteryPromptDialog(dismiss: () -> Unit, allow: () -> Unit) {
    BasicAlertDialog(onDismissRequest = dismiss) {
        BatteryPromptDialogContent(dismiss = dismiss, allow = allow)
    }
}

@Composable
internal fun BatteryPromptDialogContent(dismiss: () -> Unit, allow: () -> Unit) {
    Surface(
        shape = AlertDialogDefaults.shape,
        color = YapSheetPalette.SheetWhite,
        tonalElevation = AlertDialogDefaults.TonalElevation
    ) {
        Column(Modifier.padding(24.dp)) {
            Text(
                "Keep nearby messaging running?",
                color = YapSheetPalette.SheetInk,
                style = MaterialTheme.typography.headlineSmall
            )
            Spacer(Modifier.height(16.dp))
            Text(
                "Phones often stop apps in the background to save battery. If Yap is stopped, it cannot pass messages to nearby phones. Android will now ask whether Yap may run without battery limits. You can say no and still use Yap, and this is the only time Yap will ask.",
                color = YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.bodyMedium
            )
            Spacer(Modifier.height(24.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(onClick = dismiss) { Text("Not now", color = YapSheetPalette.SheetMuted) }
                Spacer(Modifier.width(8.dp))
                TextButton(onClick = allow) { Text("Continue", color = YapSheetPalette.PillActiveText) }
            }
        }
    }
}

/** Plain, general advice. Phone makers name these settings differently, so it does not pretend to be exact. */
@Composable
internal fun KeepsStoppingHelp() {
    var open by remember { mutableStateOf(false) }
    YapSheetActionRow(
        title = "If nearby messaging keeps stopping",
        subtitle = if (open) "Hide background tips" else "Helpful if your phone pauses Yap",
        icon = Icons.Outlined.BatteryChargingFull,
        onClick = { open = !open }
    )
    AnimatedVisibility(visible = open, enter = YapMotion.enterOr(yapMotionAllowed()) { YapMotion.expandIn() }, exit = YapMotion.exitOr(yapMotionAllowed()) { YapMotion.expandOut() }) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(bottom = 8.dp)
                .clip(RoundedCornerShape(14.dp))
                .background(YapSheetPalette.SheetSurface)
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            val muted = YapSheetPalette.SheetMuted
            val ink = YapSheetPalette.SheetInk
            Text("Some phone makers close apps in the background more aggressively than Android does. Settings are named differently on each phone, so look for something close to these:", color = muted, style = MaterialTheme.typography.bodySmall)
            Text("• In the phone's battery or app settings, set Yap to \"Unrestricted\", \"No restrictions\" or \"Don't optimise\".", color = ink, style = MaterialTheme.typography.bodySmall)
            Text("• Turn off any \"Put unused apps to sleep\", \"Adaptive battery\" or similar option for Yap.", color = ink, style = MaterialTheme.typography.bodySmall)
            Text("• Allow Yap to run or start in the background, and to start automatically, if your phone has that option.", color = ink, style = MaterialTheme.typography.bodySmall)
            Text("• Leave Yap's notification visible. It is what lets Android keep nearby messaging running.", color = ink, style = MaterialTheme.typography.bodySmall)
            Text("• Don't swipe Yap away from recent apps on phones that treat that as a force stop.", color = ink, style = MaterialTheme.typography.bodySmall)
            Text("If your phone has a battery saver or \"ultra power saving\" mode, turn it off while you need nearby messaging.", color = muted, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun BatteryPromptDialogPreview() {
    YapTheme {
        Box(
            Modifier.fillMaxSize().background(Ink).background(Color.Black.copy(alpha = 0.55f)).padding(24.dp),
            contentAlignment = Alignment.Center
        ) {
            BatteryPromptDialogContent(dismiss = {}, allow = {})
        }
    }
}
