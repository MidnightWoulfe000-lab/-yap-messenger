package org.yapmessenger.app

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** The Wake-ups sub-page of Connections: the three ways and what each one does. */
@Composable
internal fun WakeUpsPage(options: InternetOptions, locked: Boolean, back: () -> Unit) {
    val links = androidx.compose.ui.platform.LocalUriHandler.current
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Wake-ups", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                WakeUps.all.forEach { way ->
                    val usable = way.id != UnifiedPushWakeUps.id || options.unifiedPushAvailable
                    val chosen = options.wakeUps == way.id
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(YapShapes.Small)
                            .selectable(selected = chosen, enabled = usable && !locked, role = Role.RadioButton, onClick = { options.setWakeUps(way.id) })
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        RadioButton(selected = chosen, onClick = null, enabled = usable && !locked)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(way.label, color = if (usable) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.titleMedium)
                            Text(
                                when (way.id) {
                                    JustYap.id -> "Yap checks for messages itself: every 30 seconds while open, every 15 minutes in the background with nearby messaging on."
                                    BuiltInWakeUps.id -> "No extra app. Yap keeps one quiet connection to ntfy.envs.net so friends can wake it. Android shows a small notification while this is on."
                                    else -> "A distributor app such as ntfy wakes Yap when a friend sends a message. The wake-up carries nothing and comes through Tor. ntfy.sh often refuses Tor, so in the ntfy app set the server to ntfy.envs.net."
                                },
                                color = YapSheetPalette.SheetMuted,
                                style = MaterialTheme.typography.bodyMedium
                            )
                        }
                    }
                    if (way.id == BuiltInWakeUps.id && chosen) BuiltInChoices(options, locked)
                }
                if (!options.unifiedPushAvailable) {
                    Text(
                        "UnifiedPush needs a distributor app on this phone, such as ntfy. Install one, then come back here.",
                        color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.bodyMedium
                    )
                    TextButton(onClick = { runCatching { links.openUri(UnifiedPushWakeUps.DISTRIBUTOR_HELP) } }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Text("Get ntfy (ntfy.sh)", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** The Advanced sub-page of Connections: how the mesh and internet messages work, the nearby log and battery tips. */
@Composable
internal fun AdvancedConnectionsPage(status: String, locked: Boolean, back: () -> Unit) {
    val context = LocalContext.current
    var copied by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Advanced", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                Text("Mesh", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
                Text(
                    "Sends encrypted messages to phones in range over Bluetooth and Wi-Fi, even in the background. No internet, router or hotspot needed. Queued messages survive a restart.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                Text("Messages over the internet", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
                Text(
                    "When a friend is not nearby, your encrypted message also waits on public relays, and their Yap collects it when it is online. Everything goes through Tor, so relays cannot see who you are. Relays can see that someone posted or asked at a given time, never what a message says. Turn this off and Yap makes no internet connections for messages.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                KeepsStoppingHelp()
                StatusNoteText(status, locked, onlyProblems = true)
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                Text("Mesh log", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
                Text(
                    "Recent Bluetooth and Wi-Fi steps, to help fix connection problems. It lists events only, never names, addresses or messages, and is cleared when Yap closes. If Yap crashed, the last crash is added at the end.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                OutlinedButton(
                    onClick = {
                        val clipboard = context.getSystemService(android.content.ClipboardManager::class.java)
                        clipboard?.setPrimaryClip(android.content.ClipData.newPlainText("Yap mesh log", CrashLog.withLog(context, MeshLog.text())))
                        copied = true
                    },
                    shape = YapShapes.Medium,
                    border = BorderStroke(1.dp, YapSheetPalette.SheetBorder),
                    colors = ButtonDefaults.outlinedButtonColors(contentColor = YapSheetPalette.SheetInk),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) { Text(if (copied) "Copied. Paste it where you need it" else "Copy mesh log") }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** The relays seen in the last hour, newest first. Rows are keyed by host so a row keeps its place while the times change. */
@Composable
internal fun RelaysPage(back: () -> Unit) {
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) { while (true) { nowMs = System.currentTimeMillis(); kotlinx.coroutines.delay(5_000) } }
    val seen = InternetActivity.relayTimes.entries
        .filter { nowMs - it.value in 0..RELAY_LIST_MS }
        .sortedByDescending { it.value }
        .map { it.key to it.value }
    val health = InternetActivity.relayHealth
    // Relays not heard in the last hour that have something to say (refused, not answering) follow the others.
    val silent = health.values
        .filter { h -> seen.none { it.first.equals(h.host, ignoreCase = true) } && relayHealthLine(h, nowMs) != null }
        .sortedBy { it.host }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Relays", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 4.dp)
            ) {
                if (seen.isEmpty() && silent.isEmpty()) {
                    Text("No relays in the last hour.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 12.dp))
                }
                seen.forEachIndexed { index, (host, at) ->
                    key(host) {
                        if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        val line = health[host.lowercase()]?.let { relayHealthLine(it, nowMs) }
                        YapSheetActionRow(title = relayShortName(host), subtitle = listOfNotNull(agoLabel(nowMs - at), line).joinToString("\n"), icon = Icons.Outlined.Dns)
                    }
                }
                silent.forEachIndexed { index, h ->
                    key("silent-${h.host}") {
                        if (index > 0 || seen.isNotEmpty()) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetActionRow(title = relayShortName(h.host), subtitle = relayHealthLine(h, nowMs).orEmpty(), icon = Icons.Outlined.Dns)
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

/** Enhanced security: one master switch, then the privacy and security options that were spread over Settings and Connections. */
@Composable
internal fun EnhancedSecurityContent(
    appLockEnabled: Boolean,
    appLockUnavailable: String?,
    onAppLock: (Boolean) -> Unit,
    hideNames: Boolean,
    onHideNames: (Boolean) -> Unit,
    showText: Boolean,
    onShowText: (Boolean) -> Unit,
    options: InternetOptions,
    locked: Boolean,
    openIdentity: () -> Unit,
    back: () -> Unit,
    /** Whether "Turn Flare off" is on; null where Flare is not shown, and then there is no row. */
    flareOff: Boolean? = null,
    onFlareOff: (Boolean) -> Unit = {},
    /** True when there are flares on this phone that turning Flare off would delete. */
    flaresHeld: () -> Boolean = { false },
    /** What the master switch changed, so that turning it off can put it back. */
    memory: EnhancedSecurityMemory = remember { EnhancedSecurityMemory.inMemory() }
) {
    val available = buildSet {
        if (appLockUnavailable == null) add(SecurityOption.AppLock)
        if (!locked) { add(SecurityOption.HideNames); add(SecurityOption.DirectTor) }
        add(SecurityOption.HideText)
        if (flareOff != null) add(SecurityOption.FlareOff)
    }
    val state = SecurityState(
        on = buildSet {
            if (appLockEnabled) add(SecurityOption.AppLock)
            if (hideNames) add(SecurityOption.HideNames)
            if (!showText) add(SecurityOption.HideText)
            if (options.direct) add(SecurityOption.DirectTor)
            if (flareOff == true) add(SecurityOption.FlareOff)
        },
        available = available
    )
    val masterOn = EnhancedSecurityRules.masterOn(state)
    var askedForAppLock by remember { mutableStateOf(false) }
    // Waiting for the person to agree to the flares being deleted.
    var confirm by remember { mutableStateOf<(() -> Unit)?>(null) }

    fun set(option: SecurityOption, private: Boolean) {
        when (option) {
            SecurityOption.AppLock -> { askedForAppLock = private; onAppLock(private) }
            SecurityOption.HideNames -> onHideNames(private)
            SecurityOption.HideText -> onShowText(!private)
            SecurityOption.DirectTor -> options.setDirect(private)
            SecurityOption.FlareOff -> onFlareOff(private)
        }
    }
    fun byHand(option: SecurityOption, private: Boolean) { memory.changedByHand(option); set(option, private) }
    fun unlessFlaresWouldGo(deletes: Boolean, action: () -> Unit) { if (deletes && flaresHeld()) confirm = action else action() }
    fun master(on: Boolean) {
        if (on) {
            val changes = EnhancedSecurityRules.toTurnOn(state)
            unlessFlaresWouldGo(SecurityOption.FlareOff in changes) {
                val remembered = EnhancedSecurityRules.rememberedAfterTurnOn(state, memory.remembered())
                changes.forEach { set(it, true) }
                memory.remember(remembered)
            }
        } else {
            val back = EnhancedSecurityRules.toTurnOff(state, memory.remembered())
            askedForAppLock = false
            back.forEach { set(it, false) }
            memory.clear()
        }
    }

    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Enhanced security", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 4.dp).padding(bottom = 24.dp)
            ) {
                YapSheetSwitchRow(
                    title = "Enhanced security",
                    subtitle = "Sets everything below to its most private.\n" +
                        "${EnhancedSecurityRules.count(state)} of ${state.available.size} protections on",
                    icon = Icons.Outlined.Shield,
                    checked = masterOn,
                    switchModifier = Modifier.testTag("security-master").semantics { contentDescription = "Enhanced security" },
                    onCheckedChange = ::master
                )
                val notes = buildList {
                    if (askedForAppLock && !appLockEnabled && appLockUnavailable == null) add("App lock did not turn on.")
                    if (appLockUnavailable != null) add("App lock is not available on this phone, so it is not counted.")
                    if (locked) add("Yap is locked, so group names and Direct through Tor cannot be changed and are not counted.")
                }
                if (notes.isNotEmpty()) Text(
                    notes.joinToString("\n"),
                    color = YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(bottom = 8.dp).testTag("security-notes").semantics { liveRegion = LiveRegionMode.Polite }
                )
                HorizontalDivider(thickness = 3.dp, color = YapSheetPalette.SheetDivider)
                YapSheetSwitchRow(
                    title = "App lock",
                    subtitle = if (appLockUnavailable == null) "Fingerprint, face or phone PIN to open Yap" else "Not available on this phone",
                    icon = Icons.Outlined.Lock,
                    checked = appLockEnabled,
                    enabled = appLockUnavailable == null,
                    switchModifier = Modifier.testTag("security-app-lock").semantics { contentDescription = "App lock" },
                    onCheckedChange = { byHand(SecurityOption.AppLock, it) }
                )
                if (appLockUnavailable != null) YapSheetInfoBanner(appLockUnavailable, danger = true, modifier = Modifier.padding(bottom = 8.dp))
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                YapSheetSwitchRow(
                    title = "Hide my real name in groups",
                    subtitle = "Pick a fresh alias for each group instead of your profile",
                    icon = Icons.Outlined.VisibilityOff,
                    checked = hideNames,
                    enabled = !locked,
                    switchModifier = Modifier.testTag("security-hide-names").semantics { contentDescription = "Hide my real name in groups" },
                    onCheckedChange = { byHand(SecurityOption.HideNames, it) }
                )
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                YapSheetSwitchRow(
                    title = "Show message text in notifications",
                    subtitle = "Hidden by default on lock screen & notifications",
                    icon = Icons.Outlined.NotificationsNone,
                    checked = showText,
                    switchModifier = Modifier.testTag("security-show-text").semantics { contentDescription = "Show message text in notifications" },
                    onCheckedChange = { byHand(SecurityOption.HideText, !it) }
                )
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                YapSheetSwitchRow(
                    title = "Direct through Tor (fallback)",
                    subtitle = "Only when both phones are open. Uses more battery.",
                    icon = Icons.Outlined.SyncAlt,
                    checked = options.direct,
                    enabled = !locked,
                    switchModifier = Modifier.testTag("security-tor").semantics { contentDescription = "Direct through Tor (fallback)" },
                    onCheckedChange = { byHand(SecurityOption.DirectTor, it) }
                )
                if (options.direct) {
                    Text(
                        options.directStatus.line,
                        color = if (options.directStatus.phase == DirectPhase.Failed) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.padding(bottom = 4.dp).semantics { liveRegion = LiveRegionMode.Polite }
                    )
                    Text(
                        "Reached directly in the last hour: ${options.reachedLastHour} " + if (options.reachedLastHour == 1) "friend" else "friends",
                        color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(bottom = 8.dp)
                    )
                }
                Text(
                    "While Yap is open, your phone can be reached directly through Tor, so a message to a friend who is also online skips the relays. Yap keeps one more Tor connection open while it is open, which uses some battery (not yet measured). Your direct address changes every week and each time you turn this off and on, and only friends you added in person are told it.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(bottom = 8.dp)
                )
                if (flareOff != null) {
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetSwitchRow(
                        title = "Turn Flare off",
                        subtitle = "Deletes the flares on this phone",
                        icon = Icons.Outlined.Bolt,
                        checked = flareOff,
                        switchModifier = Modifier.testTag("security-flare-off").semantics { contentDescription = "Turn Flare off" },
                        onCheckedChange = { off -> unlessFlaresWouldGo(off) { byHand(SecurityOption.FlareOff, off) } }
                    )
                }
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                YapSheetActionRow(
                    title = "Privacy & identity",
                    subtitle = "Your fingerprint and contacts",
                    icon = Icons.Outlined.Key,
                    onClick = openIdentity
                )
            }
        }
    }
    confirm?.let { agreed ->
        AlertDialog(
            onDismissRequest = { confirm = null },
            text = { Text("This deletes the flares on this phone, and they cannot be brought back.", Modifier.testTag("security-confirm")) },
            confirmButton = { TextButton(onClick = { confirm = null; agreed() }, Modifier.heightIn(min = 48.dp).testTag("security-confirm-yes")) { Text("Delete and turn on") } },
            dismissButton = { TextButton(onClick = { confirm = null }, Modifier.heightIn(min = 48.dp).testTag("security-confirm-no")) { Text("Cancel") } }
        )
    }
}
