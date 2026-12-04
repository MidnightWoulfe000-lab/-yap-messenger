package org.yapmessenger.app

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Groups
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

/*
 * The tap screens' pictures (owner-approved mockup, 4 December 2026): phones swinging together with
 * rings, the "linking up" wait, and the moment two people are connected. Pictures only: every step
 * shown comes from the screen's real state, and nothing here invents a device or a route.
 * Still when Android's animations are off or the in-app Reduce motion is on.
 */

/** The in-app Reduce motion switch, provided by the app around the tap screens. */
internal val LocalReduceMotion = staticCompositionLocalOf { false }

@Composable
private fun tapMotion(): Boolean = systemMotionEnabled() && !LocalReduceMotion.current

/** Lime is too pale on white, so light mode uses a deeper green for lines and dots. */
private val DeepLime = Color(0xFF4E9300)
private val SoftCobalt = Color(0xFF8D9BFF)

@Composable private fun lineLime() = if (YapSheetPalette.IsDark) Lime else DeepLime
@Composable private fun lineCobalt() = if (YapSheetPalette.IsDark) SoftCobalt else Blue

/** Two phones swinging back to back, with rings where they meet. This phone is on the left. */
@Composable
internal fun TapStage(otherLabel: String, modifier: Modifier = Modifier) {
    val motion = tapMotion()
    val lime = lineLime()
    val cobalt = lineCobalt()
    val (meet, beat, drift) = if (motion) {
        val t = rememberInfiniteTransition(label = "tap stage")
        val meet by t.animateFloat(0f, 0f, infiniteRepeatable(keyframes {
            durationMillis = 2400
            0f at 0 using FastOutSlowInEasing
            1f at 1080
            1f at 1440 using FastOutSlowInEasing
            0f at 2400
        }), label = "meet")
        val beat by t.animateFloat(0f, 1f, infiniteRepeatable(tween(2400, easing = LinearEasing)), label = "beat")
        val drift by t.animateFloat(0f, 1f, infiniteRepeatable(tween(6000, easing = LinearEasing)), label = "drift")
        Triple(meet, beat, drift)
    } else Triple(0.7f, 0.15f, 0f)
    Box(
        modifier.fillMaxWidth().height(300.dp).semantics { contentDescription = "Your phone and theirs moving back to back" },
        contentAlignment = Alignment.Center
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val c = center
            val glow = if (motion) 0.45f + 0.45f * (0.5f + 0.5f * sin(beat * 2 * PI).toFloat()) else 0.7f
            drawCircle(
                Brush.radialGradient(listOf(lime.copy(alpha = 0.22f * glow), cobalt.copy(alpha = 0.10f * glow), Color.Transparent), c, 140.dp.toPx()),
                140.dp.toPx(), c
            )
            listOf(lime, lime, cobalt).forEachIndexed { i, colour ->
                val s = if (motion) (beat + i / 3f) % 1f else 0.4f + i * 0.2f
                val alpha = if (s < 0.2f) s / 0.2f * 0.8f else 0.8f * (1 - (s - 0.2f) / 0.8f)
                drawCircle(colour.copy(alpha = alpha * if (motion) 1f else 0.6f), 105.dp.toPx() * (0.35f + 1.25f * s), c, style = Stroke(1.6.dp.toPx()))
            }
            val dots = listOf(Triple(-0.36f, -0.3f, lime), Triple(0.33f, -0.15f, cobalt), Triple(-0.24f, 0.3f, Coral), Triple(0.27f, 0.34f, lime))
            dots.forEachIndexed { i, (x, y, colour) ->
                val a = (drift + i * 0.25f) * 2 * PI
                drawCircle(colour.copy(alpha = 0.7f), (2 + i % 2).dp.toPx(),
                    Offset(c.x + x * size.width + 6.dp.toPx() * sin(a).toFloat(), c.y + y * size.height - 8.dp.toPx() * sin(a).toFloat()))
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            TapPhone("You", lime, Modifier.graphicsLayer {
                translationX = (-34f + 30f * meet) * density; rotationZ = -8f + 6f * meet
            })
            Spacer(Modifier.width(6.dp))
            TapPhone(otherLabel, cobalt, Modifier.graphicsLayer {
                translationX = (34f - 30f * meet) * density; rotationZ = 8f - 6f * meet
            })
        }
    }
}

@Composable
private fun TapPhone(label: String, edge: Color, modifier: Modifier) {
    val dark = YapSheetPalette.IsDark
    val body = if (dark) listOf(Color(0xFF222A3D), Color(0xFF141927)) else listOf(Color.White, Color(0xFFEEF1F5))
    val labelColour = if (dark) edge else if (edge == Blue) Blue else YapSheetPalette.PillActiveText
    Column(
        modifier.size(width = 88.dp, height = 168.dp)
            .clip(RoundedCornerShape(22.dp))
            .background(Brush.linearGradient(body))
            .border(2.dp, if (dark) edge else labelColour, RoundedCornerShape(22.dp))
            .padding(vertical = 14.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        Box(Modifier.size(width = 26.dp, height = 5.dp).clip(CircleShape).background(YapSheetPalette.SheetHandle))
        Text(label, color = labelColour, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.Bold, maxLines = 1)
        Box(Modifier.size(width = 30.dp, height = 4.dp).clip(CircleShape).background(YapSheetPalette.SheetHandle))
    }
}

/** "Hold phones / back to back", the second line in lime (a lime marker in light mode). */
@Composable
internal fun TapHeadline() {
    val dark = YapSheetPalette.IsDark
    Text(
        buildAnnotatedString {
            append("Hold phones\n")
            withStyle(if (dark) SpanStyle(color = Lime) else SpanStyle(background = Lime)) { append(if (dark) "back to back" else " back to back ") }
        },
        color = YapSheetPalette.SheetInk,
        style = MaterialTheme.typography.headlineMedium,
        fontWeight = FontWeight.Bold,
        textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth()
    )
}

/** A big centred title and a line under it. */
@Composable
internal fun TapTitle(title: String, detail: String) {
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
        Text(detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
    }
}

/** "Ready · NFC is on" under the tap picture. */
@Composable
internal fun TapReady() {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(lineLime()))
        Spacer(Modifier.width(8.dp))
        Text("Ready · NFC is on", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
    }
}

/** You and them, with dots running both ways between you, while the phones link up. */
@Composable
internal fun LinkingStage(otherLabel: String, modifier: Modifier = Modifier) {
    val motion = tapMotion()
    val lime = lineLime()
    val cobalt = lineCobalt()
    val (spin, run, breath) = if (motion) {
        val t = rememberInfiniteTransition(label = "linking")
        val spin by t.animateFloat(0f, 1f, infiniteRepeatable(tween(7000, easing = LinearEasing)), label = "spin")
        val run by t.animateFloat(0f, 1f, infiniteRepeatable(tween(1400, easing = FastOutSlowInEasing)), label = "run")
        val breath by t.animateFloat(0f, 1f, infiniteRepeatable(tween(1100, easing = FastOutSlowInEasing), RepeatMode.Reverse), label = "breath")
        Triple(spin, run, breath)
    } else Triple(0.1f, 0.5f, 0.5f)
    Box(
        modifier.fillMaxWidth().height(260.dp).semantics { contentDescription = "Your phone and theirs linking up" },
        contentAlignment = Alignment.Center
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val c = center
            val outer = 125.dp.toPx()
            val inner = 95.dp.toPx()
            drawCircle(cobalt.copy(alpha = 0.45f), outer, c, style = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(10f, 10f))))
            drawCircle(lime.copy(alpha = 0.3f), inner, c, style = Stroke(1.5.dp.toPx()))
            val a = spin * 2 * PI
            drawCircle(cobalt, 4.5.dp.toPx(), Offset(c.x + outer * cos(a).toFloat(), c.y + outer * sin(a).toFloat()))
            val b = -spin * 1.6 * PI + 1.0
            drawCircle(lime, 4.dp.toPx(), Offset(c.x + inner * cos(b).toFloat(), c.y + inner * sin(b).toFloat()))
            val half = 70.dp.toPx()
            drawLine(Brush.horizontalGradient(listOf(lime, cobalt), c.x - half, c.x + half), Offset(c.x - half, c.y), Offset(c.x + half, c.y), 2.dp.toPx())
            if (motion) {
                fun packet(p: Float, colour: Color, forward: Boolean) {
                    val x = if (forward) c.x - half + 2 * half * p else c.x + half - 2 * half * p
                    val fade = when { p < 0.15f -> p / 0.15f; p > 0.85f -> (1 - p) / 0.15f; else -> 1f }
                    drawCircle(colour.copy(alpha = 0.35f * fade), 9.dp.toPx(), Offset(x, c.y))
                    drawCircle(colour.copy(alpha = fade), 5.dp.toPx(), Offset(x, c.y))
                }
                packet(run, lime, true)
                packet((run + 0.5f) % 1f, cobalt, false)
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            LinkDot("You", Lime, Ink, 1f + 0.06f * breath)
            Spacer(Modifier.width(140.dp))
            LinkDot(otherLabel, Blue, Color.White, 1.06f - 0.06f * breath)
        }
    }
}

@Composable
private fun LinkDot(label: String, fill: Color, text: Color, scale: Float) {
    Box(
        Modifier.size(72.dp).graphicsLayer { scaleX = scale; scaleY = scale }.clip(CircleShape).background(fill),
        contentAlignment = Alignment.Center
    ) {
        Text(label, color = text, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.Bold, maxLines = 1,
            textAlign = TextAlign.Center, modifier = Modifier.padding(horizontal = 4.dp))
    }
}

/** A group badge with your request circling in, after asking to join. */
@Composable
internal fun RequestSentStage(modifier: Modifier = Modifier) {
    val motion = tapMotion()
    val lime = lineLime()
    val cobalt = lineCobalt()
    val (spin, fly) = if (motion) {
        val t = rememberInfiniteTransition(label = "request sent")
        val spin by t.animateFloat(0f, 1f, infiniteRepeatable(tween(9000, easing = LinearEasing)), label = "spin")
        val fly by t.animateFloat(0f, 1f, infiniteRepeatable(tween(1800, easing = FastOutSlowInEasing)), label = "fly")
        spin to fly
    } else 0.1f to 1f
    Box(modifier.fillMaxWidth().height(260.dp), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val c = center
            val outer = 125.dp.toPx()
            drawCircle(cobalt.copy(alpha = 0.45f), outer, c, style = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(10f, 10f))))
            drawCircle(lime.copy(alpha = 0.3f), 90.dp.toPx(), c, style = Stroke(1.5.dp.toPx()))
            val a = spin * 2 * PI
            drawCircle(cobalt, 4.5.dp.toPx(), Offset(c.x + outer * cos(a).toFloat(), c.y + outer * sin(a).toFloat()))
            drawCircle(Coral, 4.dp.toPx(), Offset(c.x - outer * cos(a).toFloat(), c.y - outer * sin(a).toFloat()))
            if (motion && fly < 0.95f) {
                val from = Offset(c.x - 110.dp.toPx(), c.y + 50.dp.toPx())
                val p = Offset(from.x + (c.x - from.x) * fly, from.y + (c.y - from.y) * fly)
                drawCircle(lime.copy(alpha = 0.35f), 10.dp.toPx(), p)
                drawCircle(lime, 6.dp.toPx(), p)
            }
        }
        Box(
            Modifier.size(96.dp).clip(RoundedCornerShape(30.dp)).background(YapSheetPalette.SheetSurface).border(2.dp, Blue, RoundedCornerShape(30.dp)),
            contentAlignment = Alignment.Center
        ) {
            Icon(Icons.Outlined.Groups, null, tint = if (YapSheetPalette.IsDark) SoftCobalt else Blue, modifier = Modifier.size(44.dp))
        }
    }
}

/** One line of the tap checklist: done, happening now, or still to come. */
internal enum class CheckState { Done, Now, Later }

/** The real steps of a tap, ticked off as they happen. */
@Composable
internal fun TapChecklist(items: List<Pair<String, CheckState>>, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth()
            .clip(RoundedCornerShape(20.dp))
            .background(YapSheetPalette.SheetSurface)
            .border(1.dp, YapSheetPalette.SheetBorder, RoundedCornerShape(20.dp))
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        items.forEach { (text, state) -> CheckRow(text, state) }
    }
}

@Composable
private fun CheckRow(text: String, state: CheckState) {
    val pop = remember(text) { Animatable(if (state == CheckState.Done) 0.4f else 1f) }
    val motion = tapMotion()
    LaunchedEffect(state) {
        if (state == CheckState.Done) {
            if (motion) pop.animateTo(1f, spring(dampingRatio = Spring.DampingRatioMediumBouncy)) else pop.snapTo(1f)
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(28.dp), contentAlignment = Alignment.Center) {
            when (state) {
                CheckState.Done -> Box(
                    Modifier.size(28.dp).graphicsLayer { scaleX = pop.value; scaleY = pop.value }.clip(CircleShape).background(Lime),
                    contentAlignment = Alignment.Center
                ) { Icon(Icons.Outlined.Check, null, tint = Ink, modifier = Modifier.size(18.dp)) }
                CheckState.Now -> CircularProgressIndicator(Modifier.size(20.dp), color = YapSheetPalette.PillActiveText,
                    trackColor = YapSheetPalette.SheetHandle, strokeWidth = 2.5.dp)
                CheckState.Later -> Box(Modifier.size(28.dp).border(2.dp, YapSheetPalette.SheetHandle, CircleShape))
            }
        }
        Spacer(Modifier.width(12.dp))
        Text(
            text,
            color = if (state == CheckState.Later) YapSheetPalette.SheetMuted else YapSheetPalette.SheetInk,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = if (state == CheckState.Later) FontWeight.Normal else FontWeight.SemiBold
        )
    }
}

/** "You and Ravi are friends": the new friend's avatar pops in with a burst of rings. */
@Composable
internal fun FriendsDone(name: String, onSayHello: () -> Unit, onDone: () -> Unit) {
    val motion = tapMotion()
    val burst = remember { Animatable(if (motion) 0f else 1f) }
    val pop = remember { Animatable(if (motion) 0.3f else 1f) }
    LaunchedEffect(Unit) {
        if (motion) {
            launch { burst.animateTo(1f, tween(1200)) }
            launch { pop.animateTo(1f, spring(dampingRatio = 0.5f, stiffness = Spring.StiffnessLow)) }
        }
    }
    val lime = lineLime()
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Box(Modifier.fillMaxWidth().height(280.dp), contentAlignment = Alignment.Center) {
            if (burst.value < 1f) Canvas(Modifier.fillMaxSize()) {
                val b = burst.value
                drawCircle(lime.copy(alpha = 1 - b), 90.dp.toPx() * (0.5f + 1.4f * b), center, style = Stroke(3.dp.toPx()))
                val b2 = ((b - 0.2f) / 0.8f).coerceIn(0f, 1f)
                drawCircle(SoftCobalt.copy(alpha = 1 - b2), 90.dp.toPx() * (0.5f + 1.4f * b2), center, style = Stroke(2.dp.toPx()))
                listOf(-2.4, -0.6, 0.5, 1.9, 2.8).forEachIndexed { i, angle ->
                    val r = 130.dp.toPx() * b
                    drawCircle(listOf(lime, Coral, SoftCobalt)[i % 3].copy(alpha = 1 - b), (4 - i % 2).dp.toPx(),
                        Offset(center.x + r * cos(angle).toFloat(), center.y + r * sin(angle).toFloat()))
                }
            }
            Box(Modifier.graphicsLayer { scaleX = pop.value; scaleY = pop.value }) {
                Box(Modifier.size(140.dp).clip(CircleShape).border(5.dp, Lime, CircleShape), contentAlignment = Alignment.Center) {
                    YapAvatar(name = name, size = 130)
                }
                Box(
                    Modifier.align(Alignment.BottomEnd).size(40.dp).clip(CircleShape).background(YapSheetPalette.SheetWhite).padding(4.dp)
                        .clip(CircleShape).background(Lime),
                    contentAlignment = Alignment.Center
                ) { Icon(Icons.Outlined.Check, null, tint = Ink, modifier = Modifier.size(20.dp)) }
            }
        }
        Text("You and $name\nare friends", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.Bold, textAlign = TextAlign.Center)
        Text("Only your two phones hold the keys to your chats.", color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
        Spacer(Modifier.height(8.dp))
        YapSheetPrimaryButton("Say hello", onSayHello)
        androidx.compose.material3.TextButton(onClick = onDone, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
            Text("Done", color = YapSheetPalette.SheetMuted)
        }
    }
}

/**
 * "Let Ravi into Anfield Crew?" The admin's yes after a one-hold join. It presses the same "Let in" as the group's
 * details, so the group's own rules still decide; "Not now" leaves the request there. [name] is only what the other
 * phone sent during the tap (their group name when they hide their real one), so the words say so.
 */
@Composable
internal fun LetInDialog(group: String, name: String?, groupPhoto: androidx.compose.ui.graphics.ImageBitmap?, onLetIn: () -> Unit, onNotNow: () -> Unit) {
    val who = name?.trim()?.takeIf { it.isNotEmpty() }
    Dialog(onDismissRequest = onNotNow) {
        Column(
            Modifier.fillMaxWidth()
                .clip(RoundedCornerShape(28.dp))
                .background(YapSheetPalette.SheetWhite)
                .border(1.dp, YapSheetPalette.SheetBorder, RoundedCornerShape(28.dp))
                .padding(start = 22.dp, end = 22.dp, top = 24.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                YapAvatar(name = who ?: "?", size = 52)
                Icon(Icons.AutoMirrored.Outlined.ArrowForward, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.padding(horizontal = 8.dp).size(22.dp))
                YapAvatar(group = true, size = 52, photo = groupPhoto, shape = RoundedCornerShape(16.dp))
            }
            Text(
                "Let ${who ?: "them"} into $group?",
                color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold
            )
            Text(
                if (who != null) "\"$who\" is the name on the phone you just tapped. Anyone can type any name, so only say yes if you know who they are."
                else "The person you just tapped phones with is asking to join. Only say yes if you know who they are.",
                color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium
            )
            Row(Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = onNotNow,
                    modifier = Modifier.weight(1f).heightIn(min = 52.dp),
                    shape = RoundedCornerShape(14.dp),
                    border = BorderStroke(1.dp, YapSheetPalette.SheetHandle)
                ) { Text("Not now", color = YapSheetPalette.SheetInk) }
                Button(
                    onClick = onLetIn,
                    modifier = Modifier.weight(1f).heightIn(min = 52.dp),
                    shape = RoundedCornerShape(14.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Ink)
                ) { Text("Let in", fontWeight = FontWeight.Bold) }
            }
        }
    }
}

/**
 * "Ravi wants to be friends": a friend request that came through a group. [name] is only what their phone sent, and
 * nobody checked it in person, so the words say so. "Not now" leaves it waiting in the group's member list.
 */
@Composable
internal fun FriendRequestDialog(name: String, group: String, onAccept: () -> Unit, onIgnore: () -> Unit, onNotNow: () -> Unit) {
    val who = name.trim().ifEmpty { "Someone" }
    Dialog(onDismissRequest = onNotNow) {
        Column(
            Modifier.fillMaxWidth()
                .clip(RoundedCornerShape(28.dp))
                .background(YapSheetPalette.SheetWhite)
                .border(1.dp, YapSheetPalette.SheetBorder, RoundedCornerShape(28.dp))
                .padding(start = 22.dp, end = 22.dp, top = 24.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            YapAvatar(name = who, size = 52)
            Text("$who wants to be friends", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text(
                "They asked through $group. You haven't checked them in person, and anyone can type any name, so only say yes if you know who they are.",
                color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium
            )
            Row(Modifier.fillMaxWidth().padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(
                    onClick = onNotNow,
                    modifier = Modifier.weight(1f).heightIn(min = 52.dp),
                    shape = RoundedCornerShape(14.dp),
                    border = BorderStroke(1.dp, YapSheetPalette.SheetHandle)
                ) { Text("Not now", color = YapSheetPalette.SheetInk) }
                Button(
                    onClick = onAccept,
                    modifier = Modifier.weight(1f).heightIn(min = 52.dp),
                    shape = RoundedCornerShape(14.dp),
                    colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Ink)
                ) { Text("Accept", fontWeight = FontWeight.Bold) }
            }
            TextButton(onIgnore, Modifier.align(Alignment.CenterHorizontally).heightIn(min = 48.dp)) {
                Text("Ignore", color = YapSheetPalette.SheetMuted)
            }
        }
    }
}
