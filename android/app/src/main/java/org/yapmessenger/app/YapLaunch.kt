package org.yapmessenger.app

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp

// Only the visible destination wordmark reports its position during a fresh launch.
internal val LocalLaunchTarget = compositionLocalOf<((Rect) -> Unit)?> { null }

private val EntranceEase = CubicBezierEasing(.22f, .66f, .33f, 1f)
private val TravelEase = CubicBezierEasing(.24f, .76f, .24f, 1f)

@Composable
internal fun YapLaunch(freshLaunch: Boolean, reduceMotion: Boolean, content: @Composable () -> Unit) {
    var pending by rememberSaveable { mutableStateOf(true) }
    val playing = freshLaunch && pending && !reduceMotion && systemMotionEnabled()
    val elapsed = remember { Animatable(0f) }
    var destination by remember { mutableStateOf<Rect?>(null) }
    val report = remember { { bounds: Rect -> destination = bounds } }
    LaunchedEffect(playing) {
        if (playing) elapsed.animateTo(660f, tween(660, easing = LinearEasing))
        pending = false
    }
    Box(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalLaunchTarget provides if (playing) report else null) { content() }
        if (playing) {
            val logo = painterResource(R.drawable.yap_logo)
            Canvas(Modifier.matchParentSize().pointerInput(Unit) {
                awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
            }) {
                val entrance = EntranceEase.transform((elapsed.value / 220f).coerceIn(0f, 1f))
                val travel = TravelEase.transform(((elapsed.value - 340f) / 320f).coerceIn(0f, 1f))
                drawRect(Ink, alpha = 1f - travel)
                val rise = (entrance / .68f).coerceAtMost(1f)
                val pop = if (entrance < .68f) lerp(.9f, 1.035f, rise)
                    else lerp(1.035f, 1f, (entrance - .68f) / .32f)
                val aspect = logo.intrinsicSize.width / logo.intrinsicSize.height
                val startWidth = minOf(size.width * .75f, size.height * .45f * aspect) * pop
                val start = Offset(center.x, size.height * .485f + 8.dp.toPx() * (1f - rise))
                val target = destination
                val end = target?.center ?: start
                val width = lerp(startWidth, target?.width ?: startWidth, travel)
                val height = width / aspect
                val x = lerp(start.x, end.x, travel) - width / 2
                val y = lerp(start.y, end.y, travel) - height / 2
                translate(x, y) {
                    with(logo) { draw(Size(width, height), alpha = if (target == null) rise * (1f - travel) else rise) }
                }
            }
        }
    }
}
