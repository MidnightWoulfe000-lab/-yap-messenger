package org.yapmessenger.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The most chats one forward goes to at once. */
internal const val MaxForwardTargets = 5

internal data class ForwardSection(val title: String?, val chats: List<ChatSummary>)

/**
 * The rows of the forward screen. Pending requests and groups this phone was removed from are never offered.
 * Archived chats are kept but come last. With a search there are no headings; otherwise "Recent chats" (the five most
 * recently active, never archived) come first, then the rest as "Groups" and "Friends".
 */
internal fun forwardSections(chats: List<ChatSummary>, archived: Set<String>, query: String): List<ForwardSection> {
    val order = compareBy<ChatSummary>({ it.id in archived }, { -it.lastAt })
    val eligible = chats.filter { !it.waiting && !it.removed }
    if (query.isNotBlank()) {
        val found = eligible.filter { it.name.contains(query.trim(), ignoreCase = true) }.sortedWith(order)
        return if (found.isEmpty()) emptyList() else listOf(ForwardSection(null, found))
    }
    val recent = eligible.filter { it.id !in archived && it.lastAt > 0 }.sortedWith(order).take(5)
    val rest = eligible.filter { it !in recent }.sortedWith(order)
    return listOf(
        ForwardSection("Recent chats", recent),
        ForwardSection("Groups", rest.filter { it.group }),
        ForwardSection("Friends", rest.filter { !it.group })
    ).filter { it.chats.isNotEmpty() }
}

/** A full-screen chooser for where a message goes. [send] gets the chosen chat ids; [back] leaves without sending. */
@Composable
internal fun ForwardScreen(chats: List<ChatSummary>, archived: Set<String>, count: Int, back: () -> Unit, send: (List<String>) -> Unit) {
    var chosen by rememberSaveable { mutableStateOf(listOf<String>()) }
    var query by rememberSaveable { mutableStateOf("") }
    var overLimit by remember { mutableStateOf(false) }
    val sections = remember(chats, archived, query) { forwardSections(chats, archived, query) }
    val byId = remember(chats) { chats.associateBy { it.id } }
    BackHandler(onBack = back)
    fun toggle(id: String) {
        if (id in chosen) { chosen = chosen - id; overLimit = false }
        else if (chosen.size >= MaxForwardTargets) overLimit = true
        else chosen = chosen + id
    }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk).systemBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().height(72.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = back, modifier = Modifier.size(48.dp)) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = YapSheetPalette.StageText) }
            Column(Modifier.weight(1f)) {
                Text("Forward to…", color = YapSheetPalette.StageText, style = MaterialTheme.typography.titleLarge, maxLines = 1)
                Text(if (count == 1) "1 message" else "$count messages", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.labelMedium)
            }
        }
        TextField(
            query, { query = it }, singleLine = true,
            placeholder = { Text("Search chats", color = YapSheetPalette.StageMuted.copy(alpha = 0.7f)) },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = {}),
            trailingIcon = { if (query.isNotEmpty()) IconButton(onClick = { query = "" }, modifier = Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Clear search", tint = YapSheetPalette.StageText) } },
            colors = TextFieldDefaults.colors(
                focusedTextColor = YapSheetPalette.StageText, unfocusedTextColor = YapSheetPalette.StageText,
                focusedContainerColor = Color.Transparent, unfocusedContainerColor = Color.Transparent,
                focusedIndicatorColor = Lime, unfocusedIndicatorColor = YapSheetPalette.StageBorder, cursorColor = Lime
            ),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 12.dp)
        )
        Surface(
            Modifier.weight(1f).fillMaxWidth(),
            shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp), color = YapSheetPalette.SheetWhite
        ) {
            Column(Modifier.fillMaxSize()) {
                if (sections.isEmpty()) Text(
                    if (query.isBlank()) "There are no other chats to forward to yet." else "No chats found",
                    color = YapSheetPalette.SheetMuted, modifier = Modifier.padding(24.dp)
                )
                LazyColumn(Modifier.weight(1f).padding(top = 8.dp)) {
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
                                    YapAvatar(chat.name.takeIf { chat.id.startsWith("secure:") || chat.id == "" } ?: "", chat.group, size = 48, shape = CircleShape, photo = chat.photo)
                                    if (on) Box(Modifier.align(Alignment.BottomEnd).size(20.dp).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
                                        Icon(Icons.Default.Check, null, tint = Ink, modifier = Modifier.size(14.dp))
                                    }
                                }
                                Spacer(Modifier.width(14.dp))
                                Column(Modifier.weight(1f)) {
                                    Text(chat.name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    if (chat.id in archived) Text("Archived", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
                                    else if (chat.group) Text("Group", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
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
                    Modifier.fillMaxWidth().background(YapSheetPalette.SheetSurface).padding(horizontal = 12.dp, vertical = 8.dp),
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
                                .clickable(role = Role.Button, onClickLabel = "Forward") { send(chosen) }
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
