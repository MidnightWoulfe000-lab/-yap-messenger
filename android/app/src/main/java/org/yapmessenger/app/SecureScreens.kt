package org.yapmessenger.app

import android.content.res.Configuration
import android.os.Build
import android.os.SystemClock
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ScheduleSend
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material.icons.outlined.QrCode2
import androidx.compose.material.icons.outlined.DeleteSweep
import androidx.compose.material.icons.outlined.PersonRemove
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.draw.scale
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.hypot

private const val CODE_LIFETIME_MS = 60_000L

/** What the code panel shows: the current offer, its countdown, and friends added during this visit. */
internal class PairingCode(
    val offer: PairOffer?,
    val remainingMs: Long,
    val added: List<SecureContact>,
    /** Swap even a held code for a fresh one, for when a pairing went wrong. */
    val newCode: () -> Unit = {},
    /** The code is one left over from before this page opened, still held: never offer it to anyone. */
    val stale: Boolean = false
) {
    /** The code was scanned during this visit (not left over from an earlier pairing). */
    val heldHere: Boolean get() = offer?.reserved == true && !stale
}

/**
 * The logic every code screen shares: keep an offer alive, import what the scanner returns, rotate the
 * code every minute (and re-mark it for a group invitation), and track friends added during the visit.
 */
@Composable
internal fun rememberPairingCode(model: SecureModel, startNearby: () -> Unit, joinGroup: Boolean = false, inviteGroup: String? = null): PairingCode {
    val offer = model.snapshot.offer
    val knownIds = remember { model.snapshot.contacts.map { it.id }.toSet() }
    val added = model.snapshot.contacts.filter { it.id !in knownIds }
    LaunchedEffect(offer == null) { if (offer == null) model.ensureOffer() }
    // Tells the model a pairing screen is showing, so nearby messaging that is on only for a pairing stays on.
    DisposableEffect(Unit) { model.pairingScreen(true); onDispose { model.pairingScreen(false) } }
    LaunchedEffect(model.scannedQr) {
        val code = model.scannedQr
        if (code.isNotEmpty()) {
            model.scannedQr = ""
            // Nearby messaging off: run it for this pairing only (switched off again afterwards). Without the
            // Bluetooth permission yet, turn it on the usual way, which asks for it.
            if (!model.meshEnabled && !model.startPairingNearby()) startNearby()
            model.importPairing(code, "", joinGroup || model.joinGroupScan)
        }
    }
    // A group screen that opens on a code still held from an earlier pairing that went wrong starts
    // with a fresh code: a held code can't be marked for a group ("this code is already in use").
    val groupFlow = joinGroup || inviteGroup != null || model.inviteGroup != null || model.joinGroupScan
    val heldAtEntry: String? = androidx.compose.runtime.saveable.rememberSaveable { offer?.takeIf { o -> o.reserved }?.qr.orEmpty() }.ifEmpty { null }
    LaunchedEffect(Unit) { if (groupFlow && heldAtEntry != null) model.newCode() }
    LaunchedEffect(offer?.qr, model.inviteGroup, inviteGroup) {
        val group = inviteGroup ?: model.inviteGroup
        if (group != null && offer != null && offer.qr != heldAtEntry) model.inviteToGroup(group)
    }
    val reserved = offer?.reserved == true
    val born = remember(offer?.qr) { SystemClock.elapsedRealtime() }
    var remaining by remember(offer?.qr) { mutableLongStateOf(CODE_LIFETIME_MS) }
    LaunchedEffect(offer?.qr, reserved) {
        var asked = false
        while (offer != null && !reserved) {
            remaining = (CODE_LIFETIME_MS - (SystemClock.elapsedRealtime() - born)).coerceAtLeast(0)
            if (remaining == 0L && !asked) { asked = true; model.rotateOffer() }
            delay(250)
        }
    }
    return PairingCode(offer, remaining, added, newCode = model::newCode, stale = heldAtEntry != null && offer?.qr == heldAtEntry)
}

/** The QR, its countdown and the "locked" placeholder: shared on pairing and group invite/join screens. */
@Composable
internal fun PairingCodeView(code: PairingCode, locked: Boolean, onDarkStage: Boolean = true) {
    val offer = code.offer
    val mutedColor = if (onDarkStage) YapSheetPalette.StageMuted else YapSheetPalette.SheetMuted
    val trackColor = if (onDarkStage) YapSheetPalette.StageBorder else YapSheetPalette.SheetSurface
    Column(
        Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        if (offer != null) {
            PairingQr(offer.qr)
            if (offer.reserved) {
                Text(
                    "Your code was scanned. Now scan theirs to finish connecting.",
                    color = if (onDarkStage) Lime else YapSheetPalette.PillActiveText,
                    style = MaterialTheme.typography.bodySmall
                )
                Text(
                    "Didn't work? Get a new code, then scan each other again.",
                    color = mutedColor,
                    style = MaterialTheme.typography.bodySmall,
                    textAlign = TextAlign.Center
                )
                TextButton(onClick = code.newCode, modifier = Modifier.heightIn(min = 48.dp)) {
                    Text("New code", color = if (onDarkStage) Lime else YapSheetPalette.PillActiveText, style = MaterialTheme.typography.titleSmall)
                }
            } else {
                LinearProgressIndicator(
                    progress = { code.remainingMs / CODE_LIFETIME_MS.toFloat() },
                    color = Lime,
                    trackColor = trackColor,
                    modifier = Modifier.width(216.dp).height(4.dp).clip(CircleShape)
                )
                Text("New code in ${(code.remainingMs + 999) / 1000}s", color = mutedColor, style = MaterialTheme.typography.bodySmall)
            }
        } else {
            Box(Modifier.size(216.dp), contentAlignment = Alignment.Center) {
                if (locked) Text("Protected identity is locked", color = mutedColor)
                else CircularProgressIndicator(color = Lime)
            }
        }
    }
}

@Composable
internal fun PairingScreen(
    code: PairingCode,
    locked: Boolean,
    searching: Boolean,
    identity: String,
    status: String,
    scan: () -> Unit,
    importPairing: (String, String) -> Unit,
    tapRead: (String) -> Unit,
    back: () -> Unit,
    openChat: (String) -> Unit = {}
) {
    // Tap to pair: answer as a card with this code, and read the other phone's card.
    // Friends read each other both ways, so the session takes turns reading and answering.
    val androidContext = androidx.compose.ui.platform.LocalContext.current
    val nfc = rememberNfcState()
    var got by remember { mutableStateOf(false) }
    var restarted by remember { mutableStateOf(false) }
    val tracker = rememberTapTracker(code.added.isEmpty(), waiting = code.added.isEmpty())
    NfcPairingSession(
        serve = code.offer?.qr,
        reading = !got,
        onResult = { if (it is NfcRead.Got) { got = true; restarted = false; tapRead(it.text) } else tracker.onResult(it) }
    )
    // A tap that went wrong leaves this phone waiting with a held code: "Start again" reads afresh with a new code.
    val looking = searching && !restarted
    val stuck = (got || looking || code.heldHere) && code.added.none { it.ready }
    StepBuzz(if (got) 1 else 0)
    PairingContent(
        nfc = nfc,
        tapProblem = currentTapProblem(nfc, tracker.read, tracker.timedOut),
        openNfcSettings = { openNfcSettings(androidContext) },
        code = code,
        locked = locked,
        searching = looking,
        identity = identity,
        status = status,
        scan = scan,
        importPairing = importPairing,
        onRestart = if (stuck) ({ got = false; restarted = true; code.newCode() }) else null,
        back = back,
        tapped = got || (code.heldHere && !restarted),
        openChat = openChat
    )
}

@Composable
internal fun PairingContent(
    nfc: NfcState = NfcState.None,
    tapProblem: TapProblem? = null,
    openNfcSettings: () -> Unit = {},
    code: PairingCode,
    locked: Boolean,
    searching: Boolean,
    identity: String,
    status: String,
    scan: () -> Unit,
    importPairing: (String, String) -> Unit,
    onRestart: (() -> Unit)? = null,
    back: () -> Unit,
    tapped: Boolean = false,
    openChat: (String) -> Unit = {}
) {
    val added = code.added
    // With NFC the page is just the tap; the QR code waits in a sheet. Without NFC the QR code is the page.
    val tapMain = nfc != NfcState.None
    var qrOpen by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Add a friend", back)
        if (!tapMain) Column(
            Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            PairingCodeView(code, locked, onDarkStage = true)
        }
        Spacer(Modifier.height(10.dp))
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                // The newest friend made on this screen gets the "you're friends" moment.
                val friend = added.lastOrNull { it.ready }
                val pending = added.lastOrNull { !it.ready }
                val linking = friend == null && (tapped || searching || pending != null)
                if (friend != null) {
                    FriendsDone(friend.name, onSayHello = { openChat(friend.id) }, onDone = back)
                } else if (tapMain && linking) {
                    LinkingStage("Them")
                    TapTitle("Linking up…", "You can move the phones apart now. This can take a few seconds.")
                    TapChecklist(listOf(
                        "Got their code" to CheckState.Done,
                        "Connecting to ${pending?.name?.takeIf { it.isNotBlank() } ?: "their phone"}" to CheckState.Now,
                        "Friends" to CheckState.Later
                    ))
                } else if (tapMain) {
                    TapStage("Them")
                    TapHeadline()
                    Text("Keep them together for a second. Both phones swap codes at once.", color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
                    if (tapProblem != null) TapProblemCard(tapProblem, openNfcSettings)
                    else if (nfc == NfcState.On) TapReady()
                } else {
                    YapSheetInfoBanner("This phone has no NFC, so you add friends with a QR code.")
                    QrSteps(code, locked, showCode = false, scan = scan)
                }
                if (friend == null && !tapMain && searching) {
                    Row(
                        Modifier.fillMaxWidth()
                            .clip(YapShapes.Small)
                            .background(YapSheetPalette.PillActiveBg)
                            .padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        CircularProgressIndicator(Modifier.size(20.dp), color = YapSheetPalette.PillActiveText, strokeWidth = 2.dp)
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text("Looking for their phone", color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.titleSmall)
                            Text("Keep both phones close while they connect.", color = YapSheetPalette.PillActiveText.copy(alpha = 0.8f), style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }
                if (onRestart != null && friend == null) StartAgain(onRestart)
                if (!tapMain && friend == null) added.forEach { contact ->
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (contact.ready) Icon(Icons.Outlined.CheckCircle, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(22.dp))
                        else CircularProgressIndicator(Modifier.size(20.dp), color = YapSheetPalette.PillActiveText, strokeWidth = 2.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(if (contact.ready) "${contact.name} added" else contact.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                            Text(if (contact.ready) "You can message them now." else contact.phase, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
                        }
                        if (contact.ready) TextButton(onClick = back) {
                            Text("Done", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
                if (added.isEmpty()) StatusNoteText(status, locked)
                if (tapMain && friend == null && !linking) TextButton(
                    onClick = { qrOpen = true },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) {
                    Icon(Icons.Outlined.QrCode2, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("No NFC? Use a QR code", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }
    if (tapMain && qrOpen) QrSheet(code, locked, scan, onDismiss = { qrOpen = false })
}

/** The two QR steps, the code when asked, and the scan button. */
@Composable
private fun QrSteps(code: PairingCode, locked: Boolean, showCode: Boolean, scan: () -> Unit) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            "Step 1: show your code and let your friend scan it. Step 2: scan theirs back. Both phones need to scan.",
            color = YapSheetPalette.SheetInk,
            style = MaterialTheme.typography.bodyLarge
        )
        if (showCode) PairingCodeView(code, locked, onDarkStage = false)
        YapSheetPrimaryButton(
            label = "Scan their code",
            icon = Icons.Outlined.QrCodeScanner,
            enabled = !locked && code.offer != null,
            onClick = scan
        )
    }
}

/** The QR code for phones that can't tap, in a sheet that rises part way, like the forward sheet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun QrSheet(code: PairingCode, locked: Boolean, scan: () -> Unit, onDismiss: () -> Unit) {
    YapBottomSheet("Add with a QR code", onDismiss, resizable = false) { _ ->
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp).padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Text("Add with a QR code", style = MaterialTheme.typography.titleLarge, color = YapSheetPalette.SheetInk)
            QrSteps(code, locked, showCode = true, scan = scan)
        }
    }
}

/** Lime-on-black squiggle QR: soft modules, rounded finder eyes and a ring in the middle. Still a standard, scannable QR. */
@Composable
private fun PairingQr(value: String) {
    val grid = remember(value) {
        val m = QRCodeWriter().encode(
            value,
            BarcodeFormat.QR_CODE,
            1,
            1,
            mapOf(EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M, EncodeHintType.MARGIN to 0)
        )
        Array(m.height) { y -> BooleanArray(m.width) { x -> m[x, y] } }
    }
    val ink = Lime
    Crossfade(grid, animationSpec = if (yapMotionAllowed()) YapMotion.enterTween(YapMotion.Standard) else androidx.compose.animation.core.snap(), label = "code") { g ->
        Canvas(
            Modifier.sizeIn(maxWidth = 216.dp, maxHeight = 216.dp)
                .fillMaxWidth()
                .aspectRatio(1f)
                .clip(YapShapes.Large)
                .background(Ink)
                .border(1.dp, YapSheetPalette.StageBorder, YapShapes.Large)
                .semantics { contentDescription = "Your Yap pairing code. It changes every minute." }
        ) {
            val n = g.size
            val cell = size.width / (n + 4)
            val o = cell * 2
            val centre = n / 2f
            val hole = 4.3f
            fun eye(x: Int, y: Int) = (x < 7 && y < 7) || (x >= n - 7 && y < 7) || (x < 7 && y >= n - 7)
            fun dark(x: Int, y: Int) = x in 0 until n && y in 0 until n && g[y][x] && !eye(x, y) &&
                hypot(x + .5f - centre, y + .5f - centre) > hole
            val pen = cell * .86f
            fun at(x: Int, y: Int) = Offset(o + (x + .5f) * cell, o + (y + .5f) * cell)
            for (y in 0 until n) for (x in 0 until n) if (dark(x, y)) {
                drawCircle(ink, pen / 2, at(x, y))
                if (dark(x + 1, y)) drawLine(ink, at(x, y), at(x + 1, y), pen, StrokeCap.Round)
                if (dark(x, y + 1)) drawLine(ink, at(x, y), at(x, y + 1), pen, StrokeCap.Round)
            }
            fun eyes(ex: Int, ey: Int) {
                val ring = Path().apply {
                    fillType = PathFillType.EvenOdd
                    addRoundRect(RoundRect(o + ex * cell, o + ey * cell, o + (ex + 7) * cell, o + (ey + 7) * cell, CornerRadius(cell * 2.2f)))
                    addRoundRect(RoundRect(o + (ex + 1) * cell, o + (ey + 1) * cell, o + (ex + 6) * cell, o + (ey + 6) * cell, CornerRadius(cell * 1.4f)))
                }
                drawPath(ring, ink)
                drawRoundRect(ink, Offset(o + (ex + 2) * cell, o + (ey + 2) * cell), Size(cell * 3, cell * 3), CornerRadius(cell * 1.1f))
            }
            eyes(0, 0); eyes(n - 7, 0); eyes(0, n - 7)
            drawCircle(ink, radius = cell * 3.1f, center = Offset(o + centre * cell, o + centre * cell), style = Stroke(cell * .9f))
        }
    }
}

/**
 * The model's status line. "Identity ready · experimental debug build" is the idle default and says
 * nothing new on each page, so it is hidden; anything else (locked, errors, progress) is shown.
 */
@Composable
internal fun StatusNoteText(status: String, locked: Boolean, onlyProblems: Boolean = false) {
    if (status.isBlank() || status.startsWith("Identity ready")) return
    if (onlyProblems) Text(status, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
    else YapSheetInfoBanner(status, danger = locked)
}

@Composable
private fun SecureField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    placeholder: String = "",
    singleLine: Boolean = true,
    maxLines: Int = 1,
    password: Boolean = false
) {
    val colors = OutlinedTextFieldDefaults.colors(
        focusedTextColor = YapSheetPalette.SheetInk,
        unfocusedTextColor = YapSheetPalette.SheetInk,
        focusedContainerColor = YapSheetPalette.SheetSurface,
        unfocusedContainerColor = YapSheetPalette.SheetSurface,
        focusedBorderColor = YapSheetPalette.PillActiveText,
        unfocusedBorderColor = YapSheetPalette.SheetBorder,
        cursorColor = YapSheetPalette.PillActiveText
    )
    if (password) {
        OutlinedTextField(
            value,
            onValueChange,
            label = { Text(label, color = YapSheetPalette.SheetMuted) },
            singleLine = singleLine,
            shape = YapShapes.Medium,
            colors = colors,
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth()
        )
    } else {
        OutlinedTextField(
            value,
            onValueChange,
            label = { Text(label, color = YapSheetPalette.SheetMuted) },
            placeholder = if (placeholder.isNotEmpty()) ({ Text(placeholder, color = YapSheetPalette.SheetMuted.copy(alpha = 0.7f)) }) else null,
            singleLine = singleLine,
            maxLines = maxLines,
            shape = YapShapes.Medium,
            colors = colors,
            modifier = Modifier.fillMaxWidth()
        )
    }
}

@Composable
internal fun SecureConnectionsScreen(model: SecureModel, enableMesh: () -> Unit, back: () -> Unit) {
    SecureConnectionsContent(
        relayUrl = model.relayUrl,
        localLinks = model.localLinks,
        localPeers = model.localPeers,
        meshEnabled = model.meshEnabled,
        pairingOnly = model.pairingOnly,
        locked = model.locked,
        identity = model.snapshot.identity,
        internetConnected = model.internetConnected,
        relayConfigured = model.relayConfigured,
        route = model.snapshot.route,
        status = model.status,
        enableMesh = enableMesh,
        reopen = model::reopen,
        disableMesh = model::disableMesh,
        saveRelay = model::saveRelay,
        removeRelay = model::removeRelay,
        internetMessages = model.internetMessages,
        setInternetMessages = model::switchInternetMessages,
        internetOptions = model.internetOptions,
        back = back
    )
}

/** Under "Messages over the internet": Direct when both are online, and the Wake-ups choice (docs/proposals/internet-v2-stage2.md). */
@Composable
private fun InternetExtras(options: InternetOptions, locked: Boolean) {
    val links = androidx.compose.ui.platform.LocalUriHandler.current
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        YapSheetSwitchRow(
            title = "Direct through Tor (fallback)",
            subtitle = "Only when both phones are open. Uses more battery.",
            icon = Icons.Outlined.SyncAlt,
            checked = options.direct,
            enabled = !locked,
            switchModifier = Modifier.semantics { contentDescription = "Direct through Tor (fallback)" },
            onCheckedChange = options.setDirect
        )
        if (options.direct) {
            Text(
                options.directStatus.line,
                color = if (options.directStatus.phase == DirectPhase.Failed) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.titleSmall,
                modifier = Modifier.semantics { liveRegion = androidx.compose.ui.semantics.LiveRegionMode.Polite }
            )
            Text(
                "Reached directly in the last hour: ${options.reachedLastHour} " + if (options.reachedLastHour == 1) "friend" else "friends",
                color = YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.bodyMedium
            )
        }
        Text(
            "While Yap is open, your phone can be reached directly through Tor, so a message to a friend who is also online skips the relays. Yap keeps one more Tor connection open while it is open, which uses some battery (not yet measured). Your direct address changes every week and each time you turn this off and on, and only friends you added in person are told it.",
            color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium
        )
        Text("Wake-ups", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
        WakeUps.all.forEach { way ->
            val usable = way.id != UnifiedPushWakeUps.id || options.unifiedPushAvailable
            val chosen = options.wakeUps == way.id
            Row(
                Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(YapShapes.Small)
                    .selectable(selected = chosen, enabled = usable && !locked, role = Role.RadioButton, onClick = { options.setWakeUps(way.id) })
                    .padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                androidx.compose.material3.RadioButton(selected = chosen, onClick = null, enabled = usable && !locked)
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
            androidx.compose.material3.TextButton(onClick = { runCatching { links.openUri(UnifiedPushWakeUps.DISTRIBUTOR_HELP) } }) { Text("Get ntfy (ntfy.sh)", color = YapSheetPalette.PillActiveText, fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold) }
        }
    }
}

/** Under Built-in: connect directly or through Tor, and a fresh address. Battery use is not measured yet. */
@Composable
private fun BuiltInChoices(options: InternetOptions, locked: Boolean) {
    Column(Modifier.fillMaxWidth().padding(start = 36.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        listOf(false to ("Connect directly" to "Uses less battery. ntfy.envs.net can see this phone's internet address and when it is woken, never who sent it or what it says."),
            true to ("Through Tor" to "Hides this phone's internet address from ntfy.envs.net. Uses more battery.")).forEach { (viaTor, text) ->
            val chosen = options.builtInViaTor == viaTor
            Row(
                Modifier.fillMaxWidth().heightIn(min = 52.dp).clip(YapShapes.Small)
                    .selectable(selected = chosen, enabled = !locked, role = Role.RadioButton, onClick = { options.setBuiltInViaTor(viaTor) })
                    .padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                androidx.compose.material3.RadioButton(selected = chosen, onClick = null, enabled = !locked)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(text.first, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                    Text(text.second, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
        Text(
            "Battery use has not been measured yet. Friends you added in person are given a private address for this. You can make a new one at any time; the old one then stops waking this phone.",
            color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium
        )
        androidx.compose.material3.TextButton(enabled = !locked, onClick = options.newBuiltInAddress) {
            Text("New address", color = YapSheetPalette.PillActiveText, fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold)
        }
    }
}

@Composable
internal fun SecureConnectionsContent(
    relayUrl: String,
    localLinks: List<MeshLink>,
    localPeers: Int,
    meshEnabled: Boolean,
    locked: Boolean,
    identity: String,
    internetConnected: Boolean,
    relayConfigured: Boolean,
    route: String,
    status: String,
    enableMesh: () -> Unit,
    reopen: () -> Unit,
    disableMesh: () -> Unit,
    saveRelay: (String, String, String) -> Unit,
    removeRelay: () -> Unit,
    /** Nearby messaging is running only for a pairing in progress (not switched on by the person). */
    pairingOnly: Boolean = false,
    internetMessages: Boolean = true,
    setInternetMessages: (Boolean) -> Unit = {},
    internetOptions: InternetOptions = InternetOptions.None,
    back: () -> Unit
) {
    // The old single-relay settings are hidden: messages over the internet now use public relays
    // through Tor. The parameters stay until the old relay code is removed.
    var showAdvanced by remember { mutableStateOf(false) }
    val byRadio = localLinks.groupingBy { it.label }.eachCount().entries.joinToString(", ") { "${it.value} ${it.key}" }
    val connected = when (localPeers) {
        0 -> "No phones connected"
        1 -> "1 phone connected"
        else -> "$localPeers phones connected"
    }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Connections", back)
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 22.dp).padding(bottom = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(
                Modifier.clip(YapShapes.Small)
                    .background(YapSheetPalette.StageCard)
                    .border(1.dp, if (meshEnabled || pairingOnly) Lime.copy(alpha = 0.5f) else YapSheetPalette.StageBorder, YapShapes.Small)
                    .padding(horizontal = 12.dp, vertical = 6.dp)
            ) {
                Text(
                    if (meshEnabled) "Mesh on · $connected" else if (pairingOnly) "On for pairing · $connected" else "Mesh paused",
                    color = if (meshEnabled || pairingOnly) Lime else YapSheetPalette.StageMuted,
                    style = MaterialTheme.typography.labelMedium
                )
            }
            Box(
                Modifier.clip(YapShapes.Small)
                    .background(YapSheetPalette.StageCard)
                    .border(1.dp, YapSheetPalette.StageBorder, YapShapes.Small)
                    .padding(horizontal = 12.dp, vertical = 6.dp)
            ) {
                Text(
                    if (internetMessages) "Internet on" else "Internet off",
                    color = if (internetMessages) Lime else YapSheetPalette.StageMuted,
                    style = MaterialTheme.typography.labelMedium
                )
            }
        }
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                YapSheetActionRow(
                    title = "Mesh",
                    subtitle = connected + if (byRadio.isNotEmpty() && localLinks.size == localPeers) " · $byRadio" else "",
                    icon = Icons.Outlined.Hub,
                    iconTint = if (meshEnabled) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted
                )
                Text(
                    "Sends encrypted messages to phones in range over Bluetooth and Wi-Fi, even in the background. No internet, router or hotspot needed. Queued messages survive a restart.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                if (locked) {
                    YapSheetPrimaryButton("Retry opening protected identity", reopen, enabled = true, icon = Icons.Outlined.Refresh)
                } else {
                    YapSheetPrimaryButton(
                        label = if (meshEnabled) "Restart mesh" else "Turn on mesh",
                        onClick = enableMesh,
                        enabled = identity.isNotEmpty(),
                        icon = if (meshEnabled) Icons.Outlined.Refresh else Icons.Outlined.Hub
                    )
                }
                if (meshEnabled) {
                    androidx.compose.material3.OutlinedButton(
                        onClick = disableMesh,
                        shape = YapShapes.Medium,
                        border = BorderStroke(1.dp, YapSheetPalette.SheetBorder),
                        colors = ButtonDefaults.outlinedButtonColors(contentColor = YapSheetPalette.SheetInk),
                        modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp)
                    ) { Text("Pause mesh", fontWeight = FontWeight.SemiBold) }
                }
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                YapSheetSwitchRow(
                    title = "Messages over the internet",
                    subtitle = if (internetMessages) "On" else "Off",
                    icon = Icons.Outlined.Language,
                    checked = internetMessages,
                    enabled = !locked,
                    switchModifier = Modifier.semantics { contentDescription = "Messages over the internet" },
                    onCheckedChange = setInternetMessages
                )
                Text(
                    "When a friend is not nearby, your encrypted message also waits on public relays, and their Yap collects it when it is online. Everything goes through Tor, so relays cannot see who you are. Relays can see that someone posted or asked at a given time, never what a message says. Turn this off and Yap makes no internet connections for messages.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                if (internetMessages) InternetExtras(internetOptions, locked)
                if (Build.VERSION.SDK_INT < 29) {
                    YapSheetInfoBanner("This phone can use Wi-Fi only. Bluetooth mesh needs Android 10 or later.")
                }
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                KeepsStoppingHelp()
                StatusNoteText(status, locked, onlyProblems = true)
                HorizontalDivider(color = YapSheetPalette.SheetDivider)
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 52.dp)
                        .clip(YapShapes.Small)
                        .clickable(role = Role.Button, onClick = { showAdvanced = !showAdvanced })
                        .padding(vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        "Advanced: nearby log",
                        color = YapSheetPalette.SheetInk,
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f)
                    )
                    Icon(if (showAdvanced) Icons.Default.ExpandLess else Icons.Default.ExpandMore, null, tint = YapSheetPalette.SheetMuted)
                }
                if (showAdvanced) {
                    val context = LocalContext.current
                    var copied by remember { mutableStateOf(false) }
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text("Mesh log", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
                        Text(
                            "Recent Bluetooth and Wi-Fi steps, to help fix connection problems. It lists events only, never names, addresses or messages, and is cleared when Yap closes. If Yap crashed, the last crash is added at the end.",
                            color = YapSheetPalette.SheetMuted,
                            style = MaterialTheme.typography.bodyMedium
                        )
                        androidx.compose.material3.OutlinedButton(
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
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
internal fun SecureIdentityScreen(model: SecureModel, back: () -> Unit) {
    SecureIdentityContent(
        identity = model.snapshot.identity,
        locked = model.locked,
        status = model.status,
        reopen = model::reopen,
        back = back
    )
}

@Composable
internal fun SecureIdentityContent(
    identity: String,
    locked: Boolean,
    status: String,
    reopen: () -> Unit,
    back: () -> Unit
) {
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Privacy & identity", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                Text(
                    "Chats with paired friends are private to the two of you. Keys and history stay on this phone, in Android's protected storage.",
                    color = YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.bodyLarge
                )
                if (locked) {
                    YapSheetPrimaryButton("Retry opening protected identity", onClick = reopen)
                }
                Column(
                    Modifier.fillMaxWidth()
                        .clip(YapShapes.Medium)
                        .background(YapSheetPalette.SheetSurface)
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Outlined.Fingerprint, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(22.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Your fingerprint", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                    }
                    SelectionContainer {
                        Text(
                            identity.chunked(8).chunked(2).joinToString("\n") { it.joinToString("  ") },
                            color = YapSheetPalette.SheetInk,
                            style = MaterialTheme.typography.bodyMedium,
                            fontFamily = FontFamily.Monospace
                        )
                    }
                    Text(
                        "A friend can compare this with what their phone shows to confirm it is really you.",
                        color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.bodySmall
                    )
                }
                YapSheetInfoBanner("Experimental build. Not independently security-audited.", danger = true)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("What Yap can't do yet", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                    Text("Pairing checks keys directly when you scan each other's codes, not who someone is legally.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                    Text("If you use an internet relay, its operator can see when and how much you send, not what.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                    Text("Recovering a lost phone and using several phones aren't available yet.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                }
                StatusNoteText(status, locked, onlyProblems = true)
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
internal fun SecureStorageScreen(model: SecureModel, back: () -> Unit) {
    SecureStorageContent(
        historyCount = model.snapshot.history.size,
        queuedCount = model.snapshot.queued,
        relayQueuedCount = model.relayQueued,
        locked = model.locked,
        status = model.status,
        retry = model::retry,
        clearHistory = model::clearHistory,
        back = back,
        attachmentLimit = model.snapshot.attachmentLimit,
        attachmentUsed = model.snapshot.attachmentUsed,
        attachmentRefused = model.snapshot.attachmentRefused,
        setAttachmentLimit = model::setAttachmentLimit
    )
}

@Composable
internal fun SecureStorageContent(
    historyCount: Int,
    queuedCount: Int,
    relayQueuedCount: Int,
    locked: Boolean,
    status: String,
    retry: () -> Unit,
    clearHistory: () -> Unit,
    back: () -> Unit,
    attachmentLimit: Long = 0,
    attachmentUsed: Long = 0,
    attachmentRefused: Int = 0,
    setAttachmentLimit: (Long) -> Unit = {}
) {
    var confirm by remember { mutableStateOf(false) }
    fun count(n: Int, one: String, many: String) = if (n == 0) "None" else if (n == 1) "1 $one" else "$n $many"
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Data & storage", back)
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                Column {
                    YapSheetActionRow(
                        "Saved messages",
                        count(historyCount, "message", "messages"),
                        Icons.Outlined.ChatBubbleOutline,
                        iconTint = YapSheetPalette.PillActiveText
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetActionRow(
                        "Waiting to send",
                        count(queuedCount, "encrypted message", "encrypted messages"),
                        Icons.AutoMirrored.Outlined.ScheduleSend,
                        iconTint = YapSheetPalette.PillActiveText
                    )
                    HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    YapSheetActionRow(
                        "Relay queue",
                        count(relayQueuedCount, "sealed message", "sealed messages"),
                        Icons.Outlined.Hub,
                        iconTint = YapSheetPalette.PillActiveText
                    )
                }
                Text(
                    "Messages with paired friends are encrypted on this phone and left out of cloud backups and device transfers.",
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium
                )
                FormCard {
                    AttachmentStorageSection(attachmentLimit, attachmentUsed, attachmentRefused, setAttachmentLimit, enabled = !locked)
                }
                YapSheetPrimaryButton("Send waiting messages again", retry, enabled = !locked, icon = Icons.Outlined.Refresh)
                androidx.compose.material3.OutlinedButton(
                    onClick = { confirm = true },
                    enabled = !locked,
                    shape = YapShapes.Medium,
                    border = BorderStroke(1.dp, YapSheetPalette.SheetBorder),
                    colors = ButtonDefaults.outlinedButtonColors(
                        contentColor = YapSheetPalette.SheetDanger,
                        disabledContentColor = YapSheetPalette.SheetMuted
                    ),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp)
                ) { Text("Clear message history", fontWeight = FontWeight.SemiBold) }
                YapSheetInfoBanner("Clearing history removes the messages shown here. Messages waiting to send still go out, and other phones keep their copies.")
                StatusNoteText(status, locked, onlyProblems = true)
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Clear message history?") },
        text = { Text("This removes the messages shown on this phone. Messages waiting to send will still be sent. Your contacts and keys stay.") },
        confirmButton = {
            TextButton(onClick = { clearHistory(); confirm = false }) {
                Text("Clear history", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = {
            TextButton(onClick = { confirm = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
        }
    )
}

@Composable
internal fun SecureContactScreen(contact: SecureContact?, model: SecureModel, share: (String) -> Unit, back: () -> Unit) {
    SecureContactContent(
        contact = contact,
        share = share,
        retireContact = model::retire,
        clearChat = model::clearChat,
        media = contact?.let { c -> model.snapshot.history.filter { it.contact == c.id }.map { it.message } }.orEmpty(),
        images = model.images,
        back = back
    )
}

@Composable
internal fun SecureContactContent(
    contact: SecureContact?,
    share: (String) -> Unit,
    retireContact: (String) -> Unit,
    clearChat: (String) -> Unit = {},
    media: List<ChatMessage> = emptyList(),
    images: Map<String, ImageBitmap> = emptyMap(),
    back: () -> Unit
) {
    var retire by remember { mutableStateOf(false) }
    var clear by remember { mutableStateOf(false) }
    var safetyCode by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Contact info", back)
        if (contact != null) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 16.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Box(
                    Modifier.border(2.dp, if (contact.ready) Lime else Blue, CircleShape)
                        .padding(3.dp)
                ) {
                    YapAvatar(contact.name, size = 72)
                }
                Spacer(Modifier.height(8.dp))
                Text(contact.name, color = YapSheetPalette.StageText, style = MaterialTheme.typography.headlineMedium)
                Text(
                    contact.phase,
                    color = if (contact.ready) Lime else YapSheetPalette.StageMuted,
                    style = MaterialTheme.typography.bodySmall
                )
            }
        }
        YapSheetSurface(rise = true) {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)
            ) {
                if (contact != null) {
                    YapListCard {
                        MediaAndFilesRow(media, images)
                        YapCardDivider()
                        YapSheetActionRow(
                            title = "Safety code",
                            subtitle = "Compare with ${contact.name} to double-check their key",
                            icon = Icons.Outlined.Fingerprint,
                            onClick = { safetyCode = true }
                        )
                    }
                    YapListCard {
                        YapSheetActionRow(
                            title = "Clear this chat",
                            subtitle = "Removes this chat's messages from this phone only. Nothing is sent.",
                            icon = Icons.Outlined.DeleteSweep,
                            trailing = {},
                            onClick = { clear = true }
                        )
                        YapCardDivider()
                        YapSheetActionRow(
                            title = "Remove friend",
                            subtitle = "Cancels messages still waiting to go. Copies already passed on can't be called back.",
                            icon = Icons.Outlined.PersonRemove,
                            iconTint = YapSheetPalette.SheetDanger,
                            titleColor = YapSheetPalette.SheetDanger,
                            trailing = {},
                            onClick = { retire = true }
                        )
                    }
                } else {
                    Text("Contact session has been retired", color = YapSheetPalette.SheetMuted)
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (safetyCode && contact != null) AlertDialog(
        onDismissRequest = { safetyCode = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Safety code") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(if (contact.ready) "Paired key fingerprint" else "Key fingerprint · awaiting scan back", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall)
                SelectionContainer {
                    Text(
                        contact.fingerprint.chunked(8).chunked(2).joinToString("\n") { it.joinToString("  ") },
                        color = YapSheetPalette.SheetInk,
                        style = MaterialTheme.typography.bodyMedium,
                        fontFamily = FontFamily.Monospace
                    )
                }
                Text("Compare this with ${contact.name} if you ever want to double-check their key.", style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { TextButton(onClick = { safetyCode = false }) { Text("Done", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold) } }
    )
    if (clear && contact != null) AlertDialog(
        onDismissRequest = { clear = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Clear this chat?") },
        text = { Text("This removes every message with ${contact.name} from this phone only. Nobody else is told, and the friendship stays.") },
        confirmButton = {
            TextButton(onClick = { clearChat(contact.id); clear = false }) {
                Text("Clear chat", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = { TextButton(onClick = { clear = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
    if (retire && contact != null) AlertDialog(
        onDismissRequest = { retire = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Remove friend?") },
        text = { Text("Cancel pending messages for ${contact.name} and remove the current session. Pair in person again before sending.") },
        confirmButton = {
            TextButton(onClick = { retireContact(contact.id); retire = false; back() }) {
                Text("Remove friend", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = { TextButton(onClick = { retire = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
}

@Composable
internal fun AboutContent(licences: (() -> Unit)?, onStageHeader: Boolean = false) {
    if (!onStageHeader) {
        Column(
            Modifier.fillMaxWidth()
                .clip(YapShapes.Medium)
                .background(YapSheetPalette.StageInk)
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Wordmark(48.dp)
            Text("Nobody gets to silence you.", color = Lime, style = MaterialTheme.typography.titleLarge)
            Text("Communication is a right, not a privilege.", color = YapSheetPalette.StageText, style = MaterialTheme.typography.bodyMedium)
        }
    }
    Text("Version ${BuildConfig.VERSION_NAME}", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
    if (licences != null) {
        YapSheetInfoBanner(
            "Experimental paired messaging, foreground local relaying and optional internet relay. Not independently security-audited.",
            danger = true
        )
        Text(
            "The native adapter includes libsignal under AGPLv3. Original Yap core sources remain GPLv3; dependency notices and source build instructions accompany the debug release.",
            color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium
        )
        HorizontalDivider(color = YapSheetPalette.SheetDivider)
        YapSheetActionRow(
            title = "Source & licences",
            subtitle = "Dependency notices and source build instructions",
            icon = Icons.Outlined.Description,
            onClick = licences
        )
        HorizontalDivider(color = YapSheetPalette.SheetDivider)
        if (!BuildConfig.DEBUG) {
            // Release builds carry no updater.
        } else if (!LocalInspectionMode.current) {
            DebugUpdateSection()
        } else {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("Debug build updates", style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
                Text("Build preview. Fetches the latest debug APK from GitHub when you ask.", color = YapSheetPalette.SheetMuted)
                androidx.compose.material3.OutlinedButton(
                    onClick = {},
                    shape = YapShapes.Medium,
                    border = BorderStroke(1.dp, YapSheetPalette.SheetBorder),
                    colors = ButtonDefaults.outlinedButtonColors(contentColor = YapSheetPalette.SheetInk),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                ) { Text("Check for update") }
            }
        }
    } else {
        YapSheetInfoBanner("Free, open source and offline first. GPLv3. Experimental software: it has not been independently audited.")
    }
}

@Composable
internal fun AboutMessagingScreen(licences: () -> Unit, back: () -> Unit) {
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("About Yap", back)
        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp).padding(bottom = 18.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Wordmark(52.dp)
            Text("Nobody gets to silence you.", color = Lime, style = MaterialTheme.typography.headlineMedium)
            Text("Communication is a right, not a privilege.", color = YapSheetPalette.StageText, style = MaterialTheme.typography.bodyLarge)
        }
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                AboutContent(licences, onStageHeader = true)
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
internal fun MessagingLicencesScreen(back: () -> Unit) {
    val context = LocalContext.current
    val inspecting = LocalInspectionMode.current
    var text by remember {
        mutableStateOf(
            if (inspecting) runCatching { context.assets.open("messaging-licences.txt").bufferedReader().use { it.readText() } }
                .getOrElse { "Yap Android debug messaging uses the AGPL-3.0-only libsignal endpoint and GPL-3.0-only relay core. Third-party dependencies retain their own licences." }
            else "Loading licence notices…"
        )
    }
    LaunchedEffect(Unit) {
        if (!inspecting) {
            text = withContext(Dispatchers.IO) { context.assets.open("messaging-licences.txt").bufferedReader().use { it.readText() } }
        }
    }
    MessagingLicencesContent(text, back)
}

@Composable
internal fun MessagingLicencesContent(text: String, back: () -> Unit) {
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Source & licences", back)
        YapSheetSurface {
            SelectionContainer {
                Text(
                    text,
                    color = YapSheetPalette.SheetMuted,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(22.dp)
                )
            }
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun MessagingLicencesScreenPreview() {
    YapTheme(darkTheme = false) {
        MessagingLicencesScreen(back = {})
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun SecureConnectionsScreenPreview() {
    YapTheme(darkTheme = false) {
        SecureConnectionsContent(
            relayUrl = "",
            localLinks = listOf(MeshLink.BLUETOOTH, MeshLink.WIFI_DIRECT),
            localPeers = 2,
            meshEnabled = true,
            locked = false,
            identity = "A1B2C3D4E5F60718293A4B5C6D7E8F90",
            internetConnected = false,
            relayConfigured = false,
            route = "preview-mailbox-token",
            status = "Identity ready",
            enableMesh = {},
            reopen = {},
            disableMesh = {},
            saveRelay = { _, _, _ -> },
            removeRelay = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun SecureIdentityScreenPreview() {
    YapTheme(darkTheme = false) {
        SecureIdentityContent(
            identity = "A1B2C3D4E5F60718293A4B5C6D7E8F9011223344556677889900AABBCCDDEEFF",
            locked = false,
            status = "Identity ready",
            reopen = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun SecureStorageScreenPreview() {
    YapTheme(darkTheme = false) {
        SecureStorageContent(
            historyCount = 12,
            queuedCount = 1,
            relayQueuedCount = 0,
            locked = false,
            status = "Identity ready",
            retry = {},
            clearHistory = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun PairingScreenPreview() {
    YapTheme(darkTheme = false) {
        PairingContent(
            code = PairingCode(PairOffer(qr = "yap://pair/preview-sample-offer-token", expires = 60_000L, reserved = false), 42_000L, emptyList()),
            locked = false,
            searching = false,
            identity = "A1B2C3D4E5F60718293A4B5C6D7E8F90",
            status = "Identity ready",
            scan = {},
            importPairing = { _, _ -> },
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun SecureContactScreenPreview() {
    YapTheme {
        SecureContactContent(
            contact = SecureContact(
                id = "ravi",
                name = "Ravi",
                ready = true,
                phase = "Paired · Nearby ready",
                fingerprint = "A1B2C3D4E5F60718293A4B5C6D7E8F9011223344556677889900AABBCCDDEEFF",
                route = "ravi-route"
            ),
            share = {},
            retireContact = {},
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun AboutMessagingScreenPreview() {
    YapTheme(darkTheme = false) {
        AboutMessagingScreen(licences = {}, back = {})
    }
}

/** After a tap that went wrong: forget it, get a fresh code, and let the phones tap again. */
@Composable
internal fun StartAgain(onRestart: () -> Unit) {
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Text("Stuck? Start again, then hold the phones together again.", color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.Center)
        TextButton(onClick = onRestart, modifier = Modifier.heightIn(min = 48.dp)) {
            Icon(Icons.Default.Refresh, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text("Start again", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
        }
    }
}
