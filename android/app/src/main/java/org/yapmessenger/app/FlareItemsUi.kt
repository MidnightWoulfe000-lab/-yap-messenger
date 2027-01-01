package org.yapmessenger.app

import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateRotation
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

/** How far one "Move" action takes an item, as a share of the picture, and how far one "Turn", "Bigger" or "Smaller" goes. */
private const val ItemStep = 0.1f
private const val ItemTurn = 15f
private const val ItemGrow = 1.25f

/**
 * Touches that belong to an item: one finger drags it, two pinch and turn it, and dropping it on the bin removes it. The touch is
 * taken before the caption's own gestures see it. A touch that is on no item, or that [ignored] claims, is left for them.
 */
internal suspend fun PointerInputScope.flareItemGestures(
    items: () -> List<FlareItem>,
    change: (List<FlareItem>) -> Unit,
    ignored: (Offset) -> Boolean,
    /** The id of the item being moved, or null, and whether it is over the bin. */
    held: (Int?, Boolean) -> Unit
) = awaitEachGesture {
    val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
    if (ignored(down.position)) return@awaitEachGesture
    val width = size.width.toFloat()
    val height = size.height.toFloat()
    val id = FlareItems.at(items(), down.position.x, down.position.y, width, height, 48.dp.toPx())?.id ?: return@awaitEachGesture
    down.consume()
    change(FlareItems.front(items(), id))
    var moving = false
    var pinched = false
    var over = false
    var waiting = Offset.Zero
    try {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val fingers = event.changes.filter { it.pressed }
            var pan = event.calculatePan()
            val zoom = event.calculateZoom()
            val turn = event.calculateRotation()
            event.changes.forEach { it.consume() }
            if (fingers.isEmpty()) break
            if (fingers.size > 1) pinched = true
            if (!moving) {
                waiting += pan
                if (!pinched && waiting.getDistance() <= viewConfiguration.touchSlop) continue
                moving = true
                pan = waiting
            }
            change(items().map {
                if (it.id != id) it
                else FlareItems.turned(FlareItems.resized(FlareItems.moved(it, pan.x / width, pan.y / height), zoom), turn)
            })
            // Two fingers are for size and turning: ending a pinch near the bin removes nothing.
            over = !pinched && FlareItems.overBin(fingers[0].position.x, fingers[0].position.y, width, height, density)
            held(id, over)
        }
        if (over) change(items().filter { it.id != id })
    } finally {
        held(null, false)
    }
}

/** What a screen reader finds for each item, placed where it is drawn. It takes no touches: those go by [flareItemGestures]. */
@Composable
internal fun FlareItemNodes(items: List<FlareItem>, picture: IntSize, change: (List<FlareItem>) -> Unit) {
    val density = LocalDensity.current
    fun act(id: Int, to: (FlareItem) -> FlareItem): Boolean { change(items.map { if (it.id == id) to(it) else it }); return true }
    for (item in items) key(item.id) {
        val (w, h) = FlareItems.extent(item, picture.width.toFloat(), picture.height.toFloat())
        val least = with(density) { 48.dp.toPx() }
        val wide = maxOf(w, least)
        val high = maxOf(h, least)
        Box(
            Modifier.offset { IntOffset((item.x * picture.width - wide / 2).roundToInt(), (item.y * picture.height - high / 2).roundToInt()) }
                .requiredSize(with(density) { wide.toDp() }, with(density) { high.toDp() })
                .testTag("flare-item-${item.id}")
                .semantics {
                    contentDescription = item.name
                    customActions = listOf(
                        CustomAccessibilityAction("Move up") { act(item.id) { FlareItems.moved(it, 0f, -ItemStep) } },
                        CustomAccessibilityAction("Move down") { act(item.id) { FlareItems.moved(it, 0f, ItemStep) } },
                        CustomAccessibilityAction("Move left") { act(item.id) { FlareItems.moved(it, -ItemStep, 0f) } },
                        CustomAccessibilityAction("Move right") { act(item.id) { FlareItems.moved(it, ItemStep, 0f) } },
                        CustomAccessibilityAction("Bigger") { act(item.id) { FlareItems.resized(it, ItemGrow) } },
                        CustomAccessibilityAction("Smaller") { act(item.id) { FlareItems.resized(it, 1 / ItemGrow) } },
                        CustomAccessibilityAction("Turn") { act(item.id) { FlareItems.turned(it, ItemTurn) } },
                        CustomAccessibilityAction("Remove") { change(items.filter { it.id != item.id }); true }
                    )
                }
        )
    }
}

/**
 * The sheet behind the smiley button: a field that takes the keyboard's stickers and emoji, over a grid of emoji that needs no
 * keyboard. [picture] is called on the main thread as the keyboard hands a picture over, while its permission to read it lasts.
 */
@Composable
internal fun FlareItemSheet(dismiss: () -> Unit, emoji: (String) -> Unit, picture: (PictureToSend?) -> Unit) {
    val context = LocalContext.current
    val focus = LocalFocusManager.current
    val typed = rememberTextFieldState()
    var typing by remember { mutableStateOf(false) }
    val words = typed.text.toString().trim()
    YapBottomSheet("Add an emoji or sticker", dismiss, full = typing) { close ->
        fun done(then: () -> Unit) { focus.clearFocus(); then(); close(dismiss) }
        LaunchedEffect(words) { if (isSingleEmoji(words)) done { emoji(words) } }
        Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp)) {
            Box(
                Modifier.fillMaxWidth().padding(top = 4.dp).heightIn(min = 48.dp).clip(YapShapes.Medium)
                    .background(YapSheetPalette.PillIdleBg).padding(horizontal = 14.dp, vertical = 10.dp),
                contentAlignment = Alignment.CenterStart
            ) {
                BasicTextField(
                    typed,
                    Modifier.fillMaxWidth().onFocusChanged { typing = it.isFocused }
                        .keyboardPictures { uri: Uri, types -> done { picture(readPicture(context, uri, types.firstOrNull { it.startsWith("image/") })) } }
                        .testTag("flare-item-field").semantics { contentDescription = "Emoji or sticker from your keyboard" },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = YapSheetPalette.SheetInk),
                    cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
                    decorator = { inner ->
                        if (typed.text.isEmpty()) Text("Use your keyboard", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyLarge)
                        inner()
                    }
                )
            }
            Text(
                if (words.isNotEmpty() && !isSingleEmoji(words)) "That isn't an emoji" else "Tap above for your keyboard's stickers, or pick an emoji.",
                color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 8.dp)
            )
        }
        EmojiGrid("Add", Modifier.weight(1f).fillMaxWidth().padding(horizontal = 12.dp).testTag("flare-item-grid"), YapSheetPalette.SheetInk, WindowInsets.navigationBars.asPaddingValues()) { done { emoji(it) } }
    }
}
