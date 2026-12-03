package org.yapmessenger.app

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The most chats one forward goes to at once. */
internal const val MaxForwardTargets = 5

/** How many recent chats the avatar row at the top offers. */
private const val RecentShown = 6

internal data class ForwardSection(val title: String?, val chats: List<ChatSummary>)

private fun eligible(chats: List<ChatSummary>) = chats.filter { !it.waiting && !it.removed }

/** The most recently active chats that are not archived, newest first: the round avatars at the top. */
internal fun forwardRecent(chats: List<ChatSummary>, archived: Set<String>): List<ChatSummary> =
    eligible(chats).filter { it.id !in archived && it.lastAt > 0 }.sortedByDescending { it.lastAt }.take(RecentShown)

/**
 * The full list under the avatar row. Pending requests and groups this phone was removed from are never offered. Archived chats are
 * kept but come last. Without a search the list has "Groups" and "Friends" headings; with one it is a single list with none.
 */
internal fun forwardSections(chats: List<ChatSummary>, archived: Set<String>, query: String): List<ForwardSection> {
    val order = compareBy<ChatSummary>({ it.id in archived }, { -it.lastAt }, { it.name.lowercase() })
    val all = eligible(chats)
    if (query.isNotBlank()) {
        val found = all.filter { it.name.contains(query.trim(), ignoreCase = true) }.sortedWith(order)
        return if (found.isEmpty()) emptyList() else listOf(ForwardSection(null, found))
    }
    return listOf(
        ForwardSection("Groups", all.filter { it.group }.sortedWith(order)),
        ForwardSection("Friends", all.filter { !it.group }.sortedWith(order))
    ).filter { it.chats.isNotEmpty() }
}

private val SheetRest = 0.6f
private val SheetFull = 1f

/**
 * Where a message goes, as a bottom sheet like the system share sheet: it springs up over a dimmed chat to about 60% of the screen,
 * can be dragged up to full height or down to close, and keeps the chosen chats and the send button docked at the bottom.
 * [send] gets the chosen chat ids; [back] is called after the sheet has closed without sending.
 */
@Composable
internal fun ForwardScreen(chats: List<ChatSummary>, archived: Set<String>, count: Int, back: () -> Unit, send: (List<String>) -> Unit) {
    var chosen by rememberSaveable { mutableStateOf(listOf<String>()) }
    var query by rememberSaveable { mutableStateOf("") }
    var overLimit by remember { mutableStateOf(false) }
    val motion = systemMotionEnabled()
    var shown by remember { mutableStateOf(!motion) }
    val scope = rememberCoroutineScope()
    val fraction = remember { Animatable(SheetRest) }
    val recent = remember(chats, archived) { forwardRecent(chats, archived) }
    val sections = remember(chats, archived, query) { forwardSections(chats, archived, query) }
    val byId = remember(chats) { chats.associateBy { it.id } }
    LaunchedEffect(Unit) { shown = true }
    fun leave(then: () -> Unit) { scope.launch { shown = false; if (motion) delay(260); then() } }
    BackHandler { leave(back) }
    fun toggle(id: String) {
        if (id in chosen) { chosen = chosen - id; overLimit = false }
        else if (chosen.size >= MaxForwardTargets) overLimit = true
        else chosen = chosen + id
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val fullPx = with(LocalDensity.current) { maxHeight.toPx() }
        AnimatedVisibility(shown, enter = if (motion) fadeIn(tween(200)) else EnterTransition.None, exit = if (motion) fadeOut(tween(200)) else ExitTransition.None) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f))
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClickLabel = "Close") { leave(back) }
            )
        }
        AnimatedVisibility(
            shown, Modifier.align(Alignment.BottomCenter),
            enter = if (motion) slideInVertically(spring(dampingRatio = 0.84f, stiffness = Spring.StiffnessMediumLow)) { it } else EnterTransition.None,
            exit = if (motion) slideOutVertically(tween(240, easing = FastOutLinearInEasing)) { it } else ExitTransition.None
        ) {
            Surface(
                Modifier.fillMaxWidth().height(maxHeight * fraction.value).imePadding(),
                shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), color = YapSheetPalette.SheetWhite, shadowElevation = 16.dp
            ) {
                Column(Modifier.fillMaxSize()) {
                    Box(
                        Modifier.fillMaxWidth().height(28.dp)
                            .semantics { contentDescription = "Drag to resize or close" }
                            .pointerInput(fullPx) {
                                detectVerticalDragGestures(
                                    onDragEnd = {
                                        val v = fraction.value
                                        scope.launch {
                                            when {
                                                v < 0.45f -> leave(back)
                                                v > 0.8f -> fraction.animateTo(SheetFull)
                                                else -> fraction.animateTo(SheetRest)
                                            }
                                        }
                                    }
                                ) { change, dy ->
                                    change.consume()
                                    scope.launch { fraction.snapTo((fraction.value - dy / fullPx).coerceIn(0.3f, SheetFull)) }
                                }
                            },
                        contentAlignment = Alignment.Center
                    ) { Box(Modifier.width(38.dp).height(4.dp).clip(RoundedCornerShape(50)).background(YapSheetPalette.SheetHandle)) }
                    Text(
                        "Forward to…", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.padding(horizontal = 22.dp).semantics { heading() }
                    )
                    Text(
                        if (count == 1) "1 message" else "$count messages", color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 22.dp)
                    )
                    // The same rounded pill as the chat list search.
                    Row(
                        Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 12.dp, bottom = 8.dp).height(48.dp)
                            .clip(RoundedCornerShape(50)).background(YapSheetPalette.PillIdleBg).padding(start = 14.dp, end = 6.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.Search, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(8.dp))
                        Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                            if (query.isEmpty()) Text("Search chats", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, fontSize = 15.sp)
                            BasicTextField(
                                query, { query = it }, singleLine = true,
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                                textStyle = TextStyle(color = YapSheetPalette.SheetInk, fontSize = 15.sp),
                                cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
                                modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Search chats" }
                            )
                        }
                        if (query.isNotEmpty()) IconButton(onClick = { query = "" }, modifier = Modifier.size(40.dp)) {
                            Icon(Icons.Default.Close, "Clear search", tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(20.dp))
                        }
                    }
                    if (sections.isEmpty()) Text(
                        if (query.isBlank()) "There are no other chats to forward to yet." else "No chats found",
                        color = YapSheetPalette.SheetMuted, modifier = Modifier.padding(24.dp)
                    )
                    LazyColumn(Modifier.weight(1f)) {
                        if (query.isBlank() && recent.isNotEmpty()) item(key = "recent") {
                            LazyRow(Modifier.fillMaxWidth().padding(vertical = 6.dp), contentPadding = PaddingValues(horizontal = 14.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                items(recent, key = { it.id }) { chat ->
                                    val on = chat.id in chosen
                                    Column(
                                        Modifier.width(76.dp).heightIn(min = 48.dp).clip(RoundedCornerShape(16.dp))
                                            .toggleable(on, role = Role.Checkbox) { toggle(chat.id) }
                                            .semantics { contentDescription = "Recent chat ${chat.name}" }
                                            .padding(vertical = 6.dp),
                                        horizontalAlignment = Alignment.CenterHorizontally
                                    ) {
                                        Box {
                                            YapAvatar(chat.name.takeIf { chat.id.startsWith("secure:") } ?: "", chat.group, size = 56, shape = CircleShape, photo = chat.photo)
                                            if (on) Tick(Modifier.align(Alignment.BottomEnd))
                                        }
                                        Text(
                                            chat.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelMedium,
                                            maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 4.dp)
                                        )
                                    }
                                }
                            }
                        }
                        sections.forEach { section ->
                            if (section.title != null) item(key = "h:${section.title}") {
                                Text(
                                    section.title, color = YapSheetPalette.SheetMuted, fontWeight = FontWeight.SemiBold,
                                    style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp).semantics { heading() }
                                )
                            }
                            items(section.chats, key = { "${section.title}:${it.id}" }) { chat ->
                                val on = chat.id in chosen
                                Row(
                                    Modifier.fillMaxWidth().heightIn(min = 64.dp)
                                        .background(if (on) YapSheetPalette.PillActiveBg else Color.Transparent)
                                        .toggleable(on, role = Role.Checkbox) { toggle(chat.id) }
                                        .padding(horizontal = 18.dp, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Box {
                                        YapAvatar(chat.name.takeIf { chat.id.startsWith("secure:") } ?: "", chat.group, size = 48, shape = CircleShape, photo = chat.photo)
                                        if (on) Tick(Modifier.align(Alignment.BottomEnd))
                                    }
                                    Spacer(Modifier.width(14.dp))
                                    Column(Modifier.weight(1f)) {
                                        Text(chat.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        if (chat.id in archived) Text("Archived", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
                                    }
                                }
                            }
                        }
                    }
                    if (overLimit) Text(
                        "You can forward to up to $MaxForwardTargets chats at a time.",
                        color = YapSheetPalette.SheetDanger, style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp).semantics { liveRegion = LiveRegionMode.Polite }
                    )
                    if (chosen.isNotEmpty()) Row(
                        Modifier.fillMaxWidth().background(YapSheetPalette.SheetSurface).navigationBarsPadding().padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            items(chosen, key = { it }) { id ->
                                val name = byId[id]?.name.orEmpty()
                                Row(
                                    Modifier.heightIn(min = 48.dp).clip(RoundedCornerShape(24.dp))
                                        .background(YapSheetPalette.PillActiveBg).border(1.dp, Lime, RoundedCornerShape(24.dp))
                                        .clickable(role = Role.Button, onClickLabel = "Remove $name") { toggle(id) }
                                        .padding(start = 14.dp, end = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Text(name, color = YapSheetPalette.SheetInk, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 120.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Icon(Icons.Default.Close, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(16.dp))
                                }
                            }
                        }
                        Spacer(Modifier.width(10.dp))
                        Box(contentAlignment = Alignment.TopEnd) {
                            Box(
                                Modifier.size(56.dp).background(Lime, CircleShape).clip(CircleShape)
                                    .clickable(role = Role.Button, onClickLabel = "Forward") { leave { send(chosen) } }
                                    .semantics { contentDescription = if (chosen.size == 1) "Send to 1 chat" else "Send to ${chosen.size} chats" },
                                contentAlignment = Alignment.Center
                            ) { Icon(Icons.AutoMirrored.Filled.Send, null, tint = Ink) }
                            Box(
                                Modifier.offset(x = 4.dp, y = (-4).dp).defaultMinSize(minWidth = 22.dp, minHeight = 22.dp).background(Ink, CircleShape).padding(horizontal = 5.dp),
                                contentAlignment = Alignment.Center
                            ) { Text("${chosen.size}", color = Lime, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold) }
                        }
                    }
                }
            }
        }
    }
}

/** The lime tick on a chosen chat's avatar, as in the chat list. */
@Composable
private fun Tick(modifier: Modifier) {
    Box(modifier.size(20.dp).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
        Icon(Icons.Default.Check, null, tint = Ink, modifier = Modifier.size(14.dp))
    }
}
