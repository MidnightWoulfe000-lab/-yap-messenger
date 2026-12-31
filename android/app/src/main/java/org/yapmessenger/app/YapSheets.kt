package org.yapmessenger.app

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

private const val RestHeight = 0.6f

/**
 * The one bottom sheet in Yap, used for Attach, Forward, the tab editor, media and files, the avatar picker and the QR code.
 *
 * It rises over a dimmed screen with the app's spring, and is closed by the dim area, Back or a drag down. The close waits for the exit
 * animation itself, so the timing lives in [YapMotion] and not here. With motion off it appears and goes at once.
 *
 * [resizable] sheets are about 60% high and can be dragged up to full height (Attach, Forward). Others are as tall as their content.
 * [content] gets a `close` function: call it with what should happen once the sheet has gone (for example sending), or use [onDismiss] directly
 * to leave without waiting.
 */
@Composable
internal fun YapBottomSheet(
    label: String,
    onDismiss: () -> Unit,
    resizable: Boolean = true,
    /** True takes the sheet to its full height, such as while the keyboard is up and the room is short. */
    full: Boolean = false,
    content: @Composable ColumnScope.(close: (() -> Unit) -> Unit) -> Unit
) {
    val motion = yapMotionAllowed()
    val visible = remember { MutableTransitionState(!motion).apply { targetState = true } }
    val scope = rememberCoroutineScope()
    val fraction = remember { Animatable(RestHeight) }
    val pulled = remember { Animatable(0f) }
    var closing by remember { mutableStateOf(false) }
    fun close(then: () -> Unit) {
        if (closing) return
        closing = true
        visible.targetState = false
        scope.launch {
            snapshotFlow { visible.currentState }.first { !it }
            then()
        }
    }
    BackHandler { close(onDismiss) }
    LaunchedEffect(full) { if (full) fraction.snapTo(1f) else if (fraction.value == 1f) fraction.snapTo(RestHeight) }
    // At its full height for the keyboard, the sheet stops below the status bar. A height is used rather than inset padding,
    // which overflowed the stack when it was added and taken away around the keyboard padding.
    val statusBar = if (full) with(LocalDensity.current) { WindowInsets.statusBars.getTop(this).toDp() } else 0.dp
    BoxWithConstraints(Modifier.fillMaxSize().semantics { paneTitle = label }) {
        val tallest = maxHeight - statusBar
        val fullPx = with(LocalDensity.current) { maxHeight.toPx() }
        val closePx = with(LocalDensity.current) { 96.dp.toPx() }
        AnimatedVisibility(
            visibleState = visible,
            enter = YapMotion.enterOr(motion) { YapMotion.scrimIn() },
            exit = YapMotion.exitOr(motion) { YapMotion.scrimOut() }
        ) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = YapMotion.ScrimAlpha))
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClickLabel = "Close") { close(onDismiss) }
            )
        }
        AnimatedVisibility(
            visibleState = visible,
            modifier = Modifier.align(Alignment.BottomCenter),
            enter = YapMotion.enterOr(motion) { YapMotion.sheetEnter() },
            exit = YapMotion.exitOr(motion) { YapMotion.sheetExit() }
        ) {
            Surface(
                Modifier.fillMaxWidth()
                    .then(if (resizable) Modifier.height(minOf(maxHeight * fraction.value, tallest)) else Modifier.heightIn(max = maxHeight * 0.92f))
                    .graphicsLayer { translationY = pulled.value }
                    .imePadding(),
                shape = YapShapes.Sheet, color = YapSheetPalette.SheetWhite, shadowElevation = 16.dp
            ) {
                Column(if (resizable) Modifier.fillMaxSize() else Modifier.fillMaxWidth()) {
                    Box(
                        Modifier.fillMaxWidth().height(28.dp)
                            .semantics { contentDescription = if (resizable) "Drag to resize or close" else "Drag down to close" }
                            .pointerInput(fullPx, resizable) {
                                detectVerticalDragGestures(
                                    onDragEnd = {
                                        scope.launch {
                                            if (resizable) {
                                                val v = fraction.value
                                                when {
                                                    v < 0.45f -> close(onDismiss)
                                                    v > 0.8f -> fraction.animateTo(1f, YapMotion.sheetSpring())
                                                    else -> fraction.animateTo(RestHeight, YapMotion.sheetSpring())
                                                }
                                            } else if (pulled.value > closePx) close(onDismiss)
                                            else pulled.animateTo(0f, YapMotion.sheetSpring())
                                        }
                                    },
                                    onDragCancel = { scope.launch { pulled.snapTo(0f) } }
                                ) { change, dy ->
                                    change.consume()
                                    scope.launch {
                                        if (resizable) fraction.snapTo((fraction.value - dy / fullPx).coerceIn(0.3f, 1f))
                                        else pulled.snapTo((pulled.value + dy).coerceAtLeast(0f))
                                    }
                                }
                            },
                        contentAlignment = Alignment.Center
                    ) { Box(Modifier.width(38.dp).height(4.dp).clip(CircleShape).background(YapSheetPalette.SheetHandle)) }
                    content { then -> close(then) }
                }
            }
        }
    }
}
