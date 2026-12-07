package org.yapmessenger.app

import android.content.res.Configuration
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.animation.core.*
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.*

/** A friend shown under "Direct through Tor": only what [reach] says, never an address. */
internal data class DirectFriendLine(val name: String, val photo: ImageBitmap?, val reach: DirectReach)

@Composable
internal fun NetworkScreen(
    preview: Boolean,
    reduceMotion: Boolean,
    manage: () -> Unit,
    back: () -> Unit,
    meshPeers: Int = 0,
    internet: Boolean = false,
    meshVisible: Boolean = false,
    meshLinks: List<MeshLink> = emptyList(),
    myName: String = "",
    myColour: Color = Lime,
    myPhoto: ImageBitmap? = null,
    myAvatar: AvatarSpec? = null,
    directFriends: List<DirectFriendLine> = emptyList(),
    directPhase: DirectPhase = DirectPhase.Off,
    openRelays: () -> Unit = {}
) {
    val on = meshVisible
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(preview) { while (!preview) { nowMs = System.currentTimeMillis(); kotlinx.coroutines.delay(5_000) } }
    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        Column(Modifier.fillMaxSize()) {
            YapSheetStageHeader("Mesh activity", back) {
                IconButton(onClick = manage, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Outlined.Settings, "Network details", tint = YapSheetPalette.StageText)
                }
            }
            NetworkVisualisation(
                preview = preview,
                reduceMotion = reduceMotion,
                meshPeers = meshPeers,
                internet = internet,
                modifier = Modifier.fillMaxWidth().height(296.dp).padding(horizontal = 16.dp),
                meshLinks = meshLinks,
                myName = myName,
                myColour = myColour,
                myPhoto = myPhoto,
                myAvatar = myAvatar,
                directFriends = if (preview) emptyList() else directFriends,
                nowMs = nowMs
            )

            YapSheetSurface(modifier = Modifier.weight(1f)) {
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                            Text(
                                if (preview) "3 sample devices" else "Your network",
                                color = YapSheetPalette.SheetInk,
                                style = MaterialTheme.typography.titleLarge.copy(fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp)
                            )
                            if (preview) Text(
                                "Sample data · not live devices",
                                color = YapSheetPalette.SheetMuted,
                                style = MaterialTheme.typography.bodySmall
                            )
                        }
                    }

                    if (preview || meshPeers > 0 || internet) {
                        Row(
                            Modifier.fillMaxWidth().padding(vertical = 4.dp),
                            horizontalArrangement = Arrangement.spacedBy(24.dp, Alignment.CenterHorizontally),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            if (preview || meshPeers > 0) {
                                ConnectionLegend("Local mesh", if (YapSheetPalette.IsDark) Lime else YapSheetPalette.PillActiveText, false)
                            }
                            if (preview || internet) {
                                ConnectionLegend("Internet", YapSheetPalette.SheetCobalt, true)
                            }
                        }
                    }

                    HorizontalDivider(color = YapSheetPalette.SheetDivider)

                    if (preview) {
                        YapSheetSectionLabel("Connections", Modifier.padding(top = 4.dp))
                        Column {
                            NetworkPeerRow("Ravi", "Direct · Local mesh", accent = Lime)
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            NetworkPeerRow("Priya", "Via Ravi · Local mesh", accent = Lime)
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            NetworkPeerRow("Maya", "Internet", accent = YapSheetPalette.SheetCobalt)
                        }
                    } else {
                        val labels = if (meshLinks.size == meshPeers) meshLinks.map { it.label } else List(meshPeers) { "local link" }
                        val hasPeers = labels.isNotEmpty() || internet
                        if (hasPeers) {
                            YapSheetSectionLabel("Connections", Modifier.padding(top = 4.dp))
                        }
                        Column {
                            var rendered = 0
                            labels.forEachIndexed { index, label ->
                                if (rendered++ > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                NetworkPeerRow("Mesh node ${index + 1}", "Connected · $label", Icons.Outlined.Hub, accent = Lime)
                            }
                            if (internet) {
                                if (rendered++ > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                NetworkPeerRow("Configured relay", "Connected · TLS", Icons.Outlined.Language, accent = YapSheetPalette.SheetCobalt)
                            }
                        }
                        if (meshPeers > 3) {
                            Text("Map shows three of $meshPeers active local links", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
                        }
                        if (!hasPeers) {
                            YapSheetInfoBanner(
                                text = "No devices on the mesh yet. Phones in range will show up automatically.",
                                icon = Icons.Outlined.Sensors
                            )
                        }
                        val tor = InternetActivity.tor
                        val post = InternetActivity.lastPost
                        val check = InternetActivity.lastCollect
                        val relayCount = InternetActivity.relayTimes.values.count { nowMs - it in 0..RELAY_LIST_MS }
                        if (tor != TorState.Idle || post != null || check != null || relayCount > 0) {
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            YapSheetSectionLabel("Internet", Modifier.padding(top = 4.dp))
                            Column {
                                var shown = 0
                                if (tor != TorState.Idle) {
                                    shown++
                                    NetworkPeerRow("Tor", if (tor == TorState.Ready) "Ready" else "Starting…", Icons.Outlined.Language, accent = YapSheetPalette.SheetCobalt)
                                }
                                if (post != null) {
                                    if (shown++ > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                    NetworkPeerRow("Last message sent", postLine(post, nowMs), Icons.Outlined.Language, accent = YapSheetPalette.SheetCobalt)
                                }
                                if (check != null) {
                                    if (shown++ > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                    NetworkPeerRow("Last check", collectLine(check, nowMs), Icons.Outlined.Language, accent = YapSheetPalette.SheetCobalt)
                                }
                                if (relayCount > 0) {
                                    if (shown++ > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                    NetworkPeerRow("Relays", relayCountLabel(relayCount), Icons.Outlined.Dns, accent = YapSheetPalette.SheetCobalt, onClick = openRelays)
                                }
                            }
                        }
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        YapSheetSectionLabel("Direct through Tor", Modifier.padding(top = 4.dp))
                        directLine(directPhase, directFriends.map { it.name to it.reach })?.let {
                            Text(it, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold)
                        }
                        if (directFriends.isEmpty()) {
                            Text(
                                "No friends reached directly yet. This works when both of you have Yap open.",
                                color = YapSheetPalette.SheetMuted,
                                style = MaterialTheme.typography.bodyMedium
                            )
                        } else {
                            Column {
                                directFriends.forEachIndexed { index, friend ->
                                    if (index > 0) HorizontalDivider(color = YapSheetPalette.SheetDivider)
                                    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                                        YapAvatar(friend.name, size = 40, photo = friend.photo)
                                        Spacer(Modifier.width(14.dp))
                                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                            Text(friend.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                                Box(Modifier.size(6.dp).background(YapSheetPalette.SheetCobalt, CircleShape))
                                                Text(friend.reach.label + " · via Tor", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        if (on) {
                            YapSheetActionRow(
                                title = "Mesh is on",
                                subtitle = "Phones in range can find and reach you",
                                icon = Icons.Outlined.WifiTethering,
                                iconTint = YapSheetPalette.PillActiveText,
                                onClick = manage
                            )
                        } else {
                            Spacer(Modifier.height(4.dp))
                            YapSheetPrimaryButton("Turn on mesh", manage, icon = Icons.Outlined.Hub)
                        }
                    }
                    Spacer(Modifier.height(20.dp))
                }
            }
        }
    }
}

@Composable
private fun NetworkPeerRow(
    name: String,
    connection: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector? = null,
    accent: Color = Lime,
    onClick: (() -> Unit)? = null
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp)
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (icon != null) {
            Box(
                Modifier.size(40.dp).background(YapSheetPalette.SheetSurface, CircleShape),
                contentAlignment = Alignment.Center
            ) {
                Icon(icon, null, tint = if (accent == Lime && !YapSheetPalette.IsDark) YapSheetPalette.PillActiveText else accent, modifier = Modifier.size(20.dp))
            }
            Spacer(Modifier.width(14.dp))
        } else {
            YapAvatar(name, size = 40)
            Spacer(Modifier.width(14.dp))
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(6.dp).background(accent, CircleShape))
                Text(connection, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
            }
        }
        if (onClick != null) Icon(Icons.Filled.ChevronRight, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(20.dp))
    }
}

@Composable
private fun ConnectionLegend(label: String, colour: Color, dashed: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Canvas(Modifier.size(width = 24.dp, height = 16.dp).clearAndSetSemantics {}) {
            connectionLine(colour, Offset(0f, size.height / 2), Offset(size.width, size.height / 2), dashed)
        }
        Text(label, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(start = 8.dp))
    }
}

/** The one relay node sits on the outer orbit, clear of the mesh, direct and fallback relay spots. */
private val relaySpot = Offset(.15f, .5f)

private data class VisualNode(val name: String, val subtitle: String, val x: Float, val y: Float, val local: Boolean = false, val tint: Color = Blue, val strength: Float = 1f, val tag: String = "", val relay: Boolean = false)

private data class WaveRipple(val center: Offset, val startNanos: Long, val strength: Float = 1f)

private class FabricPhysicsState(initialPositions: List<Offset>) {
    val count = initialPositions.size
    val fieldX = FloatArray(count) { initialPositions[it].x }
    val fieldY = FloatArray(count) { initialPositions[it].y }
    val fieldVelX = FloatArray(count)
    val fieldVelY = FloatArray(count)

    val gridW = 25
    val gridH = 19
    val height = FloatArray(gridW * gridH)
    private val heightVel = FloatArray(gridW * gridH)
    private val nextHeight = FloatArray(gridW * gridH)

    var waveEnergy = 0f
    var impulseCount by mutableIntStateOf(0)
    var tick by mutableLongStateOf(0L)
    var nowNanos = 0L

    fun addWaveSplash(at: Offset, strength: Float = 1f) {
        val x = at.x.coerceIn(0f, 1f)
        val y = at.y.coerceIn(0f, 1f)
        for (gy in 1 until gridH - 1) {
            val ny = gy / (gridH - 1f)
            val dy = ny - y
            for (gx in 1 until gridW - 1) {
                val nx = gx / (gridW - 1f)
                val dx = nx - x
                val d2 = dx * dx + dy * dy
                if (d2 < 0.14f) {
                    val idx = gy * gridW + gx
                    val ring = (1f - d2 * 28f) * exp(-d2 * 24f)
                    heightVel[idx] = (heightVel[idx] - ring * 4.4f * strength).coerceIn(-6f, 6f)
                }
            }
        }
        waveEnergy = max(waveEnergy, 0.35f * strength)
        impulseCount++
    }

    fun impulse(at: Offset, delta: Offset, strength: Float = 1f) {
        val len = delta.getDistance()
        if (len <= 0.0001f) return
        val dirX = delta.x / len
        val dirY = delta.y / len
        for (i in 0 until count) {
            val dx = fieldX[i] - at.x
            val dy = fieldY[i] - at.y
            val influence = exp(-(dx * dx + dy * dy) * 6.5f) * strength
            fieldVelX[i] = (fieldVelX[i] + delta.x * 6.5f * influence).coerceIn(-3f, 3f)
            fieldVelY[i] = (fieldVelY[i] + delta.y * 6.5f * influence).coerceIn(-3f, 3f)
        }
        val push = (len * 52f).coerceIn(0.15f, 3.2f) * strength
        for (gy in 1 until gridH - 1) {
            val ny = gy / (gridH - 1f)
            val dy = ny - at.y
            for (gx in 1 until gridW - 1) {
                val nx = gx / (gridW - 1f)
                val dx = nx - at.x
                val d2 = dx * dx + dy * dy
                if (d2 < 0.11f) {
                    val idx = gy * gridW + gx
                    val ahead = dx * dirX + dy * dirY
                    val wake = (ahead * 16f + 0.35f) * exp(-d2 * 34f)
                    heightVel[idx] = (heightVel[idx] + wake * push).coerceIn(-6f, 6f)
                }
            }
        }
        waveEnergy = (waveEnergy + len * 3.5f * strength).coerceAtMost(1f)
        impulseCount++
    }

    fun tapImpulse(at: Offset, strength: Float = 1f) {
        for (i in 0 until count) {
            val dx = fieldX[i] - at.x
            val dy = fieldY[i] - at.y
            val dist = sqrt(dx * dx + dy * dy).coerceAtLeast(0.04f)
            val influence = exp(-dist * dist * 6f) * strength
            fieldVelX[i] = (fieldVelX[i] + (dx / dist) * 0.85f * influence).coerceIn(-3f, 3f)
            fieldVelY[i] = (fieldVelY[i] + (dy / dist) * 0.85f * influence).coerceIn(-3f, 3f)
        }
        addWaveSplash(at, strength)
    }

    fun step(dt: Float, targets: (Int) -> Offset) {
        for (i in 0 until count) {
            val t = targets(i)
            val stiffness = if (i == 0) 14f else 21f
            val damping = if (i == 0) 3.4f else 4.3f
            val ax = (t.x - fieldX[i]) * stiffness - fieldVelX[i] * damping
            val ay = (t.y - fieldY[i]) * stiffness - fieldVelY[i] * damping
            fieldVelX[i] = (fieldVelX[i] + ax * dt).coerceIn(-3f, 3f)
            fieldVelY[i] = (fieldVelY[i] + ay * dt).coerceIn(-3f, 3f)
            fieldX[i] = (fieldX[i] + fieldVelX[i] * dt).coerceIn(-0.1f, 1.1f)
            fieldY[i] = (fieldY[i] + fieldVelY[i] * dt).coerceIn(-0.1f, 1.1f)
        }

        val subDt = dt * 0.5f
        var maxAmp = 0f
        repeat(2) {
            for (i in height.indices) nextHeight[i] = height[i]
            for (gy in 1 until gridH - 1) {
                val row = gy * gridW
                for (gx in 1 until gridW - 1) {
                    val idx = row + gx
                    val avg = (height[idx - 1] + height[idx + 1] + height[idx - gridW] + height[idx + gridW]) * 0.25f
                    val acc = (avg - height[idx]) * 180f - height[idx] * 2.4f - heightVel[idx] * 1.45f
                    val v = (heightVel[idx] + acc * subDt).coerceIn(-7f, 7f)
                    val h = (height[idx] + v * subDt).coerceIn(-1.2f, 1.2f)
                    heightVel[idx] = v
                    nextHeight[idx] = h
                    val amp = abs(h) + abs(v) * 0.2f
                    if (amp > maxAmp) maxAmp = amp
                }
            }
            for (i in nextHeight.indices) height[i] = nextHeight[i]
        }
        waveEnergy = maxAmp.coerceIn(0f, 1f)
    }

    fun isActive(targets: (Int) -> Offset): Boolean {
        if (waveEnergy > 0.002f) return true
        for (i in 0 until count) {
            val t = targets(i)
            if (abs(fieldX[i] - t.x) > 0.0008f || abs(fieldY[i] - t.y) > 0.0008f ||
                abs(fieldVelX[i]) > 0.0008f || abs(fieldVelY[i]) > 0.0008f
            ) return true
        }
        return false
    }

    fun reset(targets: (Int) -> Offset) {
        for (i in 0 until count) {
            val t = targets(i)
            fieldX[i] = t.x
            fieldY[i] = t.y
            fieldVelX[i] = 0f
            fieldVelY[i] = 0f
        }
        height.fill(0f)
        heightVel.fill(0f)
        nextHeight.fill(0f)
        waveEnergy = 0f
        nowNanos = 0L
        tick = 0L
    }
}

/** Decorative fabric and observed/sample edges are deliberately distinct layers. */
@Composable
internal fun NetworkVisualisation(
    preview: Boolean,
    reduceMotion: Boolean,
    meshPeers: Int,
    internet: Boolean,
    modifier: Modifier = Modifier,
    meshLinks: List<MeshLink> = emptyList(),
    myName: String = "",
    myColour: Color = Lime,
    myPhoto: ImageBitmap? = null,
    myAvatar: AvatarSpec? = null,
    directFriends: List<DirectFriendLine> = emptyList(),
    nowMs: Long = 0L
) {
    fun radio(i: Int) = if (meshLinks.size == meshPeers) meshLinks[i].label else "Local link"
    // One motion flag, and the loops also stop while the app is not on screen (the fabric is the costliest draw in the app).
    val motion = yapMotionAllowed() && !reduceMotion && rememberAppVisible()
    val phase = if (motion) {
        val transition = rememberInfiniteTransition(label = "Network fabric")
        transition.animateFloat(0f, (2 * PI).toFloat(), infiniteRepeatable(tween(24000, easing = YapMotion.Ambient)), label = "Fabric phase").value
    } else 0f
    val pulse = if (motion) {
        val transition = rememberInfiniteTransition(label = "Radar pulse")
        transition.animateFloat(0f, 1f, infiniteRepeatable(tween(3600, easing = YapMotion.Ambient)), label = "Radar phase").value
    } else -1f
    val violet = Violet
    // One cobalt relay node while any relay stored or answered in the last five minutes, as strong as the strongest.
    val relayStrengths = if (preview) emptyList() else InternetActivity.relayTimes.values
        .map { relayStrength(it, nowMs) }
        .filter { it > 0f }
    val relayHosts = relayStrengths
    val baseNodes = if (preview) listOf(
        VisualNode("You", "", .5f, .5f, true, myColour),
        VisualNode("Ravi", "Local mesh", .2f, .24f, tint = Blue),
        VisualNode("Priya", "Via Ravi", .8f, .24f, tint = Coral),
        VisualNode("Maya", "Internet", .2f, .76f, tint = violet)
    ) else if (meshPeers > 0 || internet) listOf(VisualNode("You", "", .5f, .5f, true, myColour)) +
        listOf(
            VisualNode("Node 1", radio(0), .8f, .24f, tint = Blue),
            VisualNode("Node 2", if (meshPeers > 1) radio(1) else "", .8f, .76f, tint = Coral),
            VisualNode("Node 3", if (meshPeers > 2) radio(2) else "", .2f, .76f, tint = violet)
        ).take(meshPeers.coerceAtMost(3)) +
        if (internet && relayHosts.isEmpty()) listOf(VisualNode("Relay", "Internet", .2f, .24f, tint = NetLink, relay = true)) else emptyList()
    else listOf(VisualNode("You", "", .5f, .5f, true, myColour))
    // Friends reached directly through Tor: only those the app has recorded, fading over the hour after the last contact.
    val directSpots = listOf(Offset(.5f, .16f), Offset(.5f, .84f), Offset(.88f, .5f))
    val directNodes = if (preview) emptyList() else directFriends
        .map { it to directStrength(it.reach.connectedNow, it.reach.minutesAgo) }
        .filter { it.second > 0f }
        .take(directSpots.size)
        .mapIndexed { i, (friend, strength) -> VisualNode(friend.name, if (friend.reach.connectedNow) "Connected" else friend.reach.label.removePrefix("Reached directly").trim(), directSpots[i].x, directSpots[i].y, tint = NetLink, strength = strength, tag = "Direct") }
    val relayNodes = if (relayStrengths.isEmpty()) emptyList() else listOf(
        VisualNode("Relays", relayCountLabel(relayStrengths.size), relaySpot.x, relaySpot.y, tint = NetLink, strength = relayStrengths.max(), relay = true)
    )
    val nodes = baseNodes + relayNodes + directNodes
    val relayIndex = if (!preview && internet && relayHosts.isEmpty()) baseNodes.lastIndex else -1
    val nodeSignature = nodes.map { it.name }
    val basePositions = remember(nodeSignature) {
        mutableStateListOf(*nodes.map { Offset(it.x, it.y) }.toTypedArray())
    }
    val transientOffsets = remember(nodeSignature) {
        mutableStateListOf(*Array(nodes.size) { Offset.Zero })
    }
    var draggedIndex by remember(nodeSignature) { mutableStateOf<Int?>(null) }
    var pointerNormalized by remember { mutableStateOf<Offset?>(null) }
    val ripples = remember { mutableStateListOf<WaveRipple>() }
    val physics = remember(nodeSignature) { FabricPhysicsState(nodes.map { Offset(it.x, it.y) }) }

    fun emitRipple(center: Offset, strength: Float = 1f) {
        if (!motion) return
        val now = System.nanoTime()
        if (ripples.size >= 4) ripples.removeAt(0)
        ripples.add(WaveRipple(center, now, strength))
        physics.nowNanos = now
    }

    fun nodePos(index: Int): Offset {
        val b = basePositions[index]
        val o = transientOffsets[index]
        return Offset((b.x + o.x).coerceIn(0.12f, 0.88f), (b.y + o.y).coerceIn(0.14f, 0.84f))
    }

    LaunchedEffect(motion, nodeSignature, ripples.size, draggedIndex, pointerNormalized != null, physics.impulseCount) {
        if (!motion) {
            ripples.clear()
            if (draggedIndex == null) {
                for (i in transientOffsets.indices) transientOffsets[i] = Offset.Zero
            }
            physics.reset(::nodePos)
            return@LaunchedEffect
        }
        var lastNanos = System.nanoTime()
        while (
            ripples.isNotEmpty() ||
            draggedIndex != null ||
            pointerNormalized != null ||
            transientOffsets.any { it.getDistance() > 0.001f } ||
            physics.isActive(::nodePos)
        ) {
            withFrameNanos {
                val now = System.nanoTime()
                val dt = ((now - lastNanos) / 1_000_000_000f).coerceIn(0.001f, 0.05f)
                lastNanos = now
                physics.nowNanos = now
                ripples.removeAll { now - it.startNanos > 1_300_000_000L }
                if (draggedIndex == null) {
                    val decay = exp(-10f * dt)
                    for (i in transientOffsets.indices) {
                        val o = transientOffsets[i]
                        if (o != Offset.Zero) {
                            val next = o * decay
                            transientOffsets[i] = if (next.getDistance() < 0.0015f) Offset.Zero else next
                        }
                    }
                }
                physics.step(dt, ::nodePos)
                physics.tick++
            }
        }
    }

    val showLabels = LocalDensity.current.fontScale <= 1.35f
    BoxWithConstraints(
        modifier
            .testTag("network-map")
            .pointerInput(nodeSignature, motion) {
                val hitRadiusPx = 42.dp.toPx()
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val wPx = size.width.toFloat().coerceAtLeast(1f)
                    val hPx = size.height.toFloat().coerceAtLeast(1f)
                    val downNorm = Offset((down.position.x / wPx).coerceIn(0f, 1f), (down.position.y / hPx).coerceIn(0f, 1f))
                    val hit = nodes.indices.minByOrNull { i ->
                        val p = nodePos(i)
                        (Offset(p.x * wPx, p.y * hPx) - down.position).getDistance()
                    }?.takeIf { i ->
                        val p = nodePos(i)
                        (Offset(p.x * wPx, p.y * hPx) - down.position).getDistance() <= hitRadiusPx
                    }
                    pointerNormalized = downNorm
                    if (motion) {
                        emitRipple(downNorm, if (hit != null) 0.85f else 1.0f)
                        physics.tapImpulse(downNorm, if (hit != null) 0.7f else 1.0f)
                    }
                    if (hit != null) {
                        draggedIndex = hit
                        val dragOrigin = basePositions[hit]
                        var prevNorm = downNorm
                        var lastRipplePos = downNorm
                        down.consume()
                        drag(down.id) { change ->
                            change.consume()
                            val next = Offset(
                                (change.position.x / wPx).coerceIn(0.12f, 0.88f),
                                (change.position.y / hPx).coerceIn(0.14f, 0.84f)
                            )
                            val stepDelta = next - prevNorm
                            prevNorm = next
                            basePositions[hit] = next
                            pointerNormalized = next
                            if (motion && stepDelta.getDistance() > 0.0005f) {
                                physics.impulse(next, stepDelta, 1.0f)
                            }
                            val pullDelta = next - dragOrigin
                            for (j in nodes.indices) {
                                if (j == hit) continue
                                val other = basePositions[j]
                                val away = other - next
                                val dist = away.getDistance()
                                val push = if (dist in 0.001f..0.24f) {
                                    (away / dist) * ((0.24f - dist) * 0.48f)
                                } else Offset.Zero
                                transientOffsets[j] = pullDelta * 0.11f + push
                            }
                            if ((next - lastRipplePos).getDistance() > 0.09f) {
                                emitRipple(next, 0.55f)
                                physics.addWaveSplash(next, 0.45f)
                                lastRipplePos = next
                            }
                        }
                        emitRipple(basePositions[hit], 0.75f)
                        physics.addWaveSplash(basePositions[hit], 0.7f)
                        draggedIndex = null
                        pointerNormalized = null
                    } else {
                        var prevNorm = downNorm
                        while (true) {
                            val event = awaitPointerEvent()
                            val active = event.changes.firstOrNull { it.id == down.id }
                            if (active == null || !active.pressed || active.isConsumed) break
                            val next = Offset((active.position.x / wPx).coerceIn(0f, 1f), (active.position.y / hPx).coerceIn(0f, 1f))
                            val stepDelta = next - prevNorm
                            prevNorm = next
                            pointerNormalized = next
                            if (motion && stepDelta.getDistance() > 0.0005f) {
                                physics.impulse(next, stepDelta, 0.65f)
                            }
                        }
                        pointerNormalized = null
                    }
                }
            }
    ) {
        val w = maxWidth
        val h = maxHeight
        Canvas(Modifier.fillMaxSize().clearAndSetSemantics {}) {
            if (physics.tick < 0L) return@Canvas
            val nowNanos = physics.nowNanos
            val activeRipples = if (motion) ripples.toList() else emptyList()
            val finger = if (motion) pointerNormalized else null
            val nodeCount = nodes.size
            val fx = FloatArray(nodeCount)
            val fy = FloatArray(nodeCount)
            val lightR = FloatArray(nodeCount)
            val lightG = FloatArray(nodeCount)
            val lightB = FloatArray(nodeCount)
            for (i in 0 until nodeCount) {
                if (motion) {
                    fx[i] = physics.fieldX[i]
                    fy[i] = physics.fieldY[i]
                } else {
                    val p = nodePos(i)
                    fx[i] = p.x
                    fy[i] = p.y
                }
                val glowTint = if (nodes[i].tint == Blue) BlueGlow else nodes[i].tint
                lightR[i] = glowTint.red
                lightG[i] = glowTint.green
                lightB[i] = glowTint.blue
            }
            val baseR = Blue.red
            val baseG = Blue.green
            val baseB = Blue.blue
            val gridW = physics.gridW
            val gridH = physics.gridH
            val hGrid = physics.height
            for (row in 0..52) for (column in 0..72) {
                val u = column / 72f * 2.3f - 1.15f
                val v = row / 52f * 2.3f - 1.15f
                val r = sqrt(u * u + v * v)
                if (r > 1.15f) continue

                val baseNx = (.5f + u * .46f + sin(v * 2f) * .025f).coerceIn(0f, 1f)
                val baseNy = (.49f + v * .35f).coerceIn(0f, 1f)

                var simH = 0f
                var simDx = 0f
                var simDy = 0f
                if (motion) {
                    val gxF = baseNx * (gridW - 1f)
                    val gyF = baseNy * (gridH - 1f)
                    val gx0 = gxF.toInt().coerceIn(0, gridW - 2)
                    val gy0 = gyF.toInt().coerceIn(0, gridH - 2)
                    val tx = gxF - gx0
                    val ty = gyF - gy0
                    val idx00 = gy0 * gridW + gx0
                    val h00 = hGrid[idx00]
                    val h10 = hGrid[idx00 + 1]
                    val h01 = hGrid[idx00 + gridW]
                    val h11 = hGrid[idx00 + gridW + 1]
                    val top = h00 + (h10 - h00) * tx
                    val bot = h01 + (h11 - h01) * tx
                    simH = top + (bot - top) * ty
                    simDx = ((h10 - h00) * (1f - ty) + (h11 - h01) * ty) * (gridW - 1f) * 0.25f
                    simDy = ((h01 - h00) * (1f - tx) + (h11 - h10) * tx) * (gridH - 1f) * 0.25f
                }

                val arg1 = u * 3.5f + v * 1.6f + phase
                val arg2 = u * 2.2f - v * 2.4f + phase * 0.55f
                val ambientH = sin(arg1) * 0.58f + sin(arg2) * 0.24f
                val ambDx = (cos(arg1) * 3.5f * 0.58f + cos(arg2) * 2.2f * 0.24f) * 0.45f
                val ambDy = (cos(arg1) * 1.6f * 0.58f - cos(arg2) * 2.4f * 0.24f) * 0.55f

                val elevation = ambientH * 0.65f + simH * 1.35f
                val slopeX = ambDx * 0.42f + simDx * 0.72f
                val slopeY = ambDy * 0.42f + simDy * 0.72f
                val invN = 1f / sqrt(slopeX * slopeX + slopeY * slopeY + 1f)
                val normX = -slopeX * invN
                val normY = -slopeY * invN
                val normZ = invN

                var px = size.width * (baseNx + slopeX * 0.010f)
                var py = size.height * (baseNy - elevation * 0.088f)
                val nx = px / size.width
                val ny = py / size.height

                var gravPullX = 0f
                var gravPullY = 0f
                var weightSum = 0f
                var accR = 0f
                var accG = 0f
                var accB = 0f
                val crest = ((elevation + 0.16f) / 0.85f).coerceIn(0f, 1.35f)

                for (i in 0 until nodeCount) {
                    val dx = fx[i] - nx
                    val dy = fy[i] - ny
                    val d2 = dx * dx + dy * dy
                    val pull = if (i == 0) exp(-d2 * 14f) * 0.13f else exp(-d2 * 22f) * 0.05f
                    gravPullX += dx * pull
                    gravPullY += dy * pull + pull * (if (i == 0) 0.04f else 0.018f)

                    val lz = (0.34f - elevation * 0.09f).coerceAtLeast(0.08f)
                    val invL = 1f / sqrt(d2 + lz * lz)
                    val hx = dx * invL
                    val hy = dy * invL
                    val hz = lz * invL + 1f
                    val invH = 1f / sqrt(hx * hx + hy * hy + hz * hz)
                    val nDotH = ((normX * hx + normY * hy + normZ * hz) * invH).coerceIn(0f, 1f)
                    val spec2 = nDotH * nDotH
                    val spec = spec2 * spec2

                    val atten = if (i == 0) exp(-d2 * 2.5f) else exp(-d2 * 11f) * 0.48f
                    val catchLight = atten * (0.16f * crest + 1.05f * spec * (0.30f + 0.70f * crest))
                    weightSum += catchLight
                    accR += lightR[i] * catchLight
                    accG += lightG[i] * catchLight
                    accB += lightB[i] * catchLight
                }
                px += gravPullX * size.width
                py += gravPullY * size.height

                var waveGlow = 0f
                if (finger != null) {
                    val dx = nx - finger.x
                    val dy = ny - finger.y
                    val dist = sqrt(dx * dx + dy * dy)
                    if (dist in 0.001f..0.22f) {
                        val push = (1f - dist / 0.22f).pow(2)
                        px += (dx / dist) * push * 9.dp.toPx()
                        py += (dy / dist) * push * 9.dp.toPx()
                        waveGlow = max(waveGlow, push * 0.45f)
                    }
                }
                for (ripple in activeRipples) {
                    val t = ((nowNanos - ripple.startNanos) / 1_300_000_000f).coerceIn(0f, 1f)
                    val dx = nx - ripple.center.x
                    val dy = ny - ripple.center.y
                    val dist = sqrt(dx * dx + dy * dy)
                    val waveRadius = t * 0.78f
                    val bandWidth = 0.10f
                    val delta = abs(dist - waveRadius)
                    if (delta < bandWidth && dist > 0.001f) {
                        val env = (1f - delta / bandWidth) * (1f - t).pow(1.3f) * ripple.strength
                        py -= env * 4.dp.toPx()
                        waveGlow = max(waveGlow, env * 0.55f)
                    }
                }
                val fade = (1f - r / 1.15f).pow(.55f)
                val rippleWeight = waveGlow * 0.55f
                val totalWeight = weightSum + rippleWeight
                val mix = totalWeight.coerceIn(0f, 1f)
                val colour = if (totalWeight > 0.0001f) {
                    val lr = ((accR + lightR[0] * rippleWeight) / totalWeight).coerceIn(0f, 1f)
                    val lg = ((accG + lightG[0] * rippleWeight) / totalWeight).coerceIn(0f, 1f)
                    val lb = ((accB + lightB[0] * rippleWeight) / totalWeight).coerceIn(0f, 1f)
                    Color(
                        red = baseR + (lr - baseR) * mix,
                        green = baseG + (lg - baseG) * mix,
                        blue = baseB + (lb - baseB) * mix,
                        alpha = ((.34f + mix * .36f) * fade).coerceIn(0f, 1f)
                    )
                } else {
                    Blue.copy(alpha = (.34f * fade).coerceIn(0f, 1f))
                }
                drawCircle(
                    colour,
                    radius = (.52f + mix * .40f).dp.toPx(),
                    center = Offset(px, py)
                )
            }
            for (ripple in activeRipples) {
                val t = ((nowNanos - ripple.startNanos) / 1_300_000_000f).coerceIn(0f, 1f)
                val centerPx = Offset(size.width * ripple.center.x, size.height * ripple.center.y)
                drawCircle(
                    Lime.copy(alpha = 0.18f * (1f - t).pow(1.4f) * ripple.strength),
                    radius = size.minDimension * (0.04f + t * 0.78f),
                    center = centerPx,
                    style = Stroke(1.3.dp.toPx())
                )
            }
            fun point(index: Int): Offset {
                val p = nodePos(index)
                return Offset(size.width * p.x, size.height * p.y)
            }
            val middle = point(0)
            if (pulse < 0f) drawCircle(Lime.copy(alpha = .18f), size.minDimension * .22f, middle, style = Stroke(1.dp.toPx()))
            else for (i in 0..2) {
                val t = (pulse + i / 3f) % 1f
                val eased = 1f - (1f - t) * (1f - t)
                drawCircle(Lime.copy(alpha = .5f * (1f - t).pow(1.4f)), size.minDimension * (.06f + .40f * eased), middle, style = Stroke(1.6.dp.toPx()))
            }
            fun link(a: Int, b: Int, internet: Boolean = false) {
                connectionLine(if (internet) NetLink else Lime, point(a), point(b), internet)
            }
            if (preview) {
                link(0, 1)
                val from = point(1)
                val to = point(2)
                val mid = (from + to) / 2f
                val delta = to - from
                val len = delta.getDistance().coerceAtLeast(1f)
                val perp = Offset(delta.y / len, -delta.x / len)
                val relay = Path().apply {
                    moveTo(from.x, from.y)
                    quadraticTo(mid.x + perp.x * 36.dp.toPx(), mid.y + perp.y * 36.dp.toPx(), to.x, to.y)
                }
                drawPath(relay, Lime, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round))
                link(0, 3, true)
            } else if (meshPeers > 0 || internet) {
                for (index in 1..meshPeers.coerceAtMost(3)) link(0, index)
                if (relayIndex >= 0) link(0, relayIndex, true)
            }
            if (!preview) for (index in baseNodes.size until nodes.size) {
                connectionLine(NetLink.copy(alpha = nodes[index].strength), point(0), point(index), true)
            }
            nodes.forEachIndexed { index, node ->
                val center = point(index)
                val colour = node.tint.copy(alpha = node.strength)
                val activeDrag = draggedIndex == index
                val radius = (if (node.local) 27 else 22).dp.toPx()
                drawCircle(
                    Brush.radialGradient(listOf(colour.copy(alpha = if (activeDrag) .52f else .35f), Color.Transparent), center, radius * 2.6f),
                    radius * 2.6f,
                    center
                )
                drawCircle(colour, radius, center)
                if (node.local || activeDrag) {
                    drawCircle(colour.copy(alpha = if (activeDrag) .75f else .45f), radius + (if (activeDrag) 6 else 4).dp.toPx(), center, style = Stroke(1.4.dp.toPx()))
                }
            }
        }
        nodes.forEachIndexed { index, node ->
            val pos = nodePos(index)
            val diameter = if (node.local) 52.dp else 42.dp
            Column(Modifier.offset(x = w * pos.x - 58.dp, y = h * pos.y - diameter / 2).width(116.dp).alpha(node.strength), horizontalAlignment = Alignment.CenterHorizontally) {
                if (node.local) {
                    Box(
                        Modifier.size(diameter)
                            .testTag("network-self")
                            .semantics { contentDescription = "Your phone" },
                        contentAlignment = Alignment.Center
                    ) {
                        YapAvatar(
                            name = myName,
                            size = 52,
                            tint = myColour,
                            shape = CircleShape,
                            photo = myPhoto,
                            avatar = myAvatar
                        )
                    }
                } else {
                    Box(Modifier.size(diameter), contentAlignment = Alignment.Center) {
                        Icon(if (node.relay) Icons.Outlined.Dns else Icons.Outlined.PhoneAndroid, null, tint = if (node.tint.luminance() > .45f) Ink else White, modifier = Modifier.size(22.dp))
                    }
                }
                if (showLabels) {
                    Text(
                        node.name,
                        color = if (node.local) myColour else White,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(top = 7.dp)
                    )
                    if (node.subtitle.isNotEmpty()) Text(node.subtitle, color = Soft, style = MaterialTheme.typography.labelSmall)
                    if (node.tag.isNotEmpty()) Text(node.tag, color = White, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 2.dp).background(NetLink.copy(alpha = .55f), CircleShape).padding(horizontal = 7.dp, vertical = 1.dp))
                }
            }
        }
    }
}

/** Explicit segments keep the internet pattern consistent on older hardware renderers. */
private fun DrawScope.connectionLine(colour: Color, start: Offset, end: Offset, dashed: Boolean) {
    if (!dashed) {
        drawLine(colour, start, end, strokeWidth = 2.dp.toPx(), cap = StrokeCap.Round)
        return
    }
    val delta = end - start
    val distance = delta.getDistance()
    if (distance <= 0f) return
    val direction = delta / distance
    var position = 0f
    val dash = 5.dp.toPx()
    val gap = 4.dp.toPx()
    while (position < distance) {
        drawLine(
            colour,
            start + direction * position,
            start + direction * min(position + dash, distance),
            strokeWidth = 2.dp.toPx(),
            cap = StrokeCap.Butt
        )
        position += dash + gap
    }
}

/** True while the activity is at least started, so endless loops can stop when Yap is in the background. */
@Composable
private fun rememberAppVisible(): Boolean {
    val lifecycle = androidx.compose.ui.platform.LocalLifecycleOwner.current.lifecycle
    var visible by remember(lifecycle) { mutableStateOf(lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)) }
    DisposableEffect(lifecycle) {
        val observer = androidx.lifecycle.LifecycleEventObserver { _, _ -> visible = lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED) }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer) }
    }
    return visible
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun NetworkScreenPreview() {
    YapTheme {
        NetworkScreen(
            preview = false,
            reduceMotion = false,
            manage = {},
            back = {},
            meshPeers = 2,
            internet = true,
            meshVisible = true,
            meshLinks = listOf(MeshLink.BLUETOOTH, MeshLink.WIFI_AWARE),
            myName = "Alex",
            myColour = Lime,
            myAvatar = SampleAvatars[2]
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun NetworkScreenEmptyPreview() {
    YapTheme {
        NetworkScreen(
            preview = false,
            reduceMotion = false,
            manage = {},
            back = {},
            meshPeers = 0,
            internet = false,
            meshVisible = true,
            myName = "Alex",
            myColour = Lime,
            myAvatar = SampleAvatars[2]
        )
    }
}
