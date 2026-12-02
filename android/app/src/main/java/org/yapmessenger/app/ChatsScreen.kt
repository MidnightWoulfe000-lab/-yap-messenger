package org.yapmessenger.app

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.activity.compose.BackHandler
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import kotlinx.coroutines.launch
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.ui.semantics.heading
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp

internal data class ChatSummary(val id: String, val name: String, val snippet: String, val time: String = "", val unread: Int = 0, val group: Boolean = false,
    val photo: androidx.compose.ui.graphics.ImageBitmap? = null,
    /** A group join attempt that has not been answered yet; it can be dismissed from the list. */
    val waiting: Boolean = false,
    /** A group this phone was removed from; it stays listed so it can be removed from this phone. */
    val removed: Boolean = false)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChatsScreen(chats: List<ChatSummary>, preview: Boolean, open: (String) -> Unit, newChat: () -> Unit, pairFirst: Boolean = false,
    newGroup: (() -> Unit)? = null, joinGroup: (() -> Unit)? = null,
    myName: String = "", myColour: Color = Lime, myPhoto: androidx.compose.ui.graphics.ImageBitmap? = null, myAvatarShape: Int = 0, meshLine: String = "", meshActive: Boolean = false, openProfile: () -> Unit = {}, openNetwork: () -> Unit = {}, dismissWaiting: (String) -> Unit = {},
    prefs: ChatPrefs = remember { ChatPrefs() }, clearHistory: ((List<String>) -> Unit)? = null, markRead: (String) -> Unit = {}) {
    var filter by rememberSaveable(preview) { mutableStateOf("All") }
    var search by rememberSaveable(preview) { mutableStateOf(false) }
    var query by rememberSaveable(preview) { mutableStateOf("") }
    var chooser by rememberSaveable { mutableStateOf(false) }
    val hasGroups = !preview && newGroup != null && joinGroup != null
    var showArchived by rememberSaveable(preview) { mutableStateOf(false) }
    var selectedRaw by rememberSaveable(preview) { mutableStateOf("") }
    var confirmClear by remember { mutableStateOf(false) }
    var muteMenu by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val archivedIds = prefs.archivedIds()
    val pinnedIds = prefs.pinnedIds()
    val archivedChats = archivedList(chats, archivedIds)
    fun flagged(c: ChatSummary) = c.unread > 0 || prefs.isMarkedUnread(c.id)
    fun matches(c: ChatSummary) = query.isBlank() || c.name.contains(query, true) || c.snippet.contains(query, true)
    val visible = if (showArchived) archivedChats.filter(::matches)
        else mainList(chats, archivedIds, pinnedIds).filter { (filter != "Groups" || it.group) && (filter != "Unread" || flagged(it)) && matches(it) }
    val selection = selectedRaw.split("\n").filter { id -> id.isNotEmpty() && chats.any { it.id == id && selectable(it) } }
    val selecting = selection.isNotEmpty()
    val picked = chats.filter { it.id in selection }
    val tabs = listOf("All", "Groups", "Unread")
    fun archive(ids: List<String>, on: Boolean) {
        prefs.setArchived(ids, on)
        selectedRaw = ""
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            val label = (if (ids.size == 1) "Chat " else "${ids.size} chats ") + if (on) "archived" else "moved back"
            if (snackbar.showSnackbar(label, "Undo", duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) prefs.setArchived(ids, !on)
        }
    }
    fun openChat(id: String) { prefs.setMarkedUnread(listOf(id), false); open(id) }
    BackHandler(enabled = selecting || showArchived) { if (selecting) selectedRaw = "" else showArchived = false }
    val rtl = androidx.compose.ui.platform.LocalLayoutDirection.current == androidx.compose.ui.unit.LayoutDirection.Rtl
    // Swipe sideways to move between the tabs. Vertical scrolling is untouched: only a mostly-horizontal drag counts.
    val swipe = Modifier.pointerInput(filter, rtl) {
        var dx = 0f
        detectHorizontalDragGestures(onDragStart = { dx = 0f }, onDragEnd = {
            val step = if (dx < -120f) 1 else if (dx > 120f) -1 else 0
            val next = tabs.indexOf(filter) + if (rtl) -step else step
            if (step != 0 && next in tabs.indices) filter = tabs[next]
        }) { _, amount -> dx += amount }
    }
    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(200.dp)
                .background(Brush.verticalGradient(listOf(Lime.copy(alpha = 0.08f), Color.Transparent)))
        )
        LazyColumn(
            Modifier.fillMaxSize().then(swipe),
            contentPadding = PaddingValues(start = 24.dp, end = 24.dp, top = 24.dp, bottom = if (pairFirst) 24.dp else 96.dp)
        ) {
            item {
                Row(
                    Modifier.fillMaxWidth().padding(bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Box(Modifier.weight(1f)) { Wordmark(64.dp) }
                    IconButton(onClick = { search = !search; if (!search) query = "" }) {
                        Icon(Icons.Default.Search, "Search chats", tint = White)
                    }
                    if (!preview) {
                        Box(
                            Modifier.size(48.dp).semantics { contentDescription = "Your profile" }.clickable(onClickLabel = "Your profile", role = Role.Button, onClick = openProfile),
                            contentAlignment = Alignment.CenterEnd
                        ) {
                            YapAvatar(myName, size = 38, tint = myColour, shape = CircleShape, photo = myPhoto, avatarShape = myAvatarShape)
                        }
                    }
                }
                if (search) {
                    Spacer(Modifier.height(10.dp))
                    OutlinedTextField(
                        query,
                        { query = it },
                        placeholder = { Text("Search chats", color = Soft.copy(alpha = 0.7f)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(16.dp),
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedTextColor = White,
                            unfocusedTextColor = White,
                            focusedContainerColor = Color(0xFF111520),
                            unfocusedContainerColor = Color(0xFF111520),
                            focusedBorderColor = Lime,
                            unfocusedBorderColor = Surface2,
                            cursorColor = Lime
                        )
                    )
                }
                Spacer(Modifier.height(16.dp))
                if (showArchived) {
                    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp), verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = { showArchived = false; selectedRaw = "" }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to chats", tint = White) }
                        Text("Archived (${archivedChats.size})", style = MaterialTheme.typography.titleLarge, color = White, modifier = Modifier.semantics { heading() })
                    }
                    HorizontalDivider(color = Surface2.copy(alpha = 0.45f))
                } else Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                    tabs.forEach { label ->
                        val on = filter == label
                        val unread = chats.sumOf { it.unread }
                        Column(
                            Modifier.width(IntrinsicSize.Max)
                                .heightIn(min = 48.dp)
                                .selectable(on, role = Role.Tab, onClick = { filter = label }),
                            verticalArrangement = Arrangement.Bottom
                        ) {
                            Text(
                                if (label == "Unread" && unread > 0) "Unread $unread" else label,
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium,
                                color = if (on) White else Soft,
                                modifier = Modifier.padding(vertical = 10.dp)
                            )
                            Box(
                                Modifier.fillMaxWidth()
                                    .height(2.5.dp)
                                    .background(if (on) Lime else Color.Transparent, CircleShape)
                            )
                        }
                    }
                }
                if (!showArchived) HorizontalDivider(color = Surface2.copy(alpha = 0.45f))
                Spacer(Modifier.height(4.dp))
                // Mesh activity: open status row matching the Hub icon used on permissions/onboarding.
                if (!showArchived) {
                Row(
                    Modifier.fillMaxWidth()
                        .heightIn(min = 52.dp)
                        .clickable(onClickLabel = "Open mesh activity", role = Role.Button, onClick = openNetwork),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.Hub, null, tint = if (meshActive) Lime else Soft, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(12.dp))
                    Text("Mesh activity", style = MaterialTheme.typography.titleMedium, color = White, maxLines = 1)
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.size(7.dp).background(if (meshActive) Lime else Soft, CircleShape))
                    Spacer(Modifier.width(8.dp))
                    Text(
                        if (preview) "3 sample devices" else meshLine,
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (meshActive) Lime else Soft,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f)
                    )
                    Icon(Icons.Default.ChevronRight, null, tint = Soft, modifier = Modifier.size(20.dp))
                }
                if (archivedChats.isNotEmpty() && filter == "All" && query.isBlank()) Row(
                    Modifier.fillMaxWidth().heightIn(min = 52.dp).clickable(onClickLabel = "Open archived chats", role = Role.Button) { showArchived = true; selectedRaw = "" },
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Icon(Icons.Outlined.Archive, null, tint = Soft, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(12.dp))
                    Text("Archived (${archivedChats.size})", style = MaterialTheme.typography.titleMedium, color = White, modifier = Modifier.weight(1f))
                    Icon(Icons.Default.ChevronRight, null, tint = Soft, modifier = Modifier.size(20.dp))
                }
                }
                Spacer(Modifier.height(6.dp))
                if (pairFirst && !showArchived) {
                    Spacer(Modifier.height(28.dp))
                    Column(
                        Modifier.fillMaxWidth().padding(vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally
                    ) {
                        Icon(Icons.Outlined.PersonAdd, null, tint = Lime, modifier = Modifier.size(44.dp))
                        Spacer(Modifier.height(14.dp))
                        Text(
                            "Add your first friend",
                            color = White,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.Bold,
                            textAlign = TextAlign.Center
                        )
                        Text(
                            "Meet in person, show your code and scan theirs. Then you can chat securely.",
                            color = Soft,
                            style = MaterialTheme.typography.bodyMedium,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 8.dp, start = 8.dp, end = 8.dp)
                        )
                        Button(
                            onClick = newChat,
                            modifier = Modifier.fillMaxWidth().padding(top = 20.dp).heightIn(min = 52.dp)
                        ) { Text("Add a friend") }
                        if (hasGroups) Row(Modifier.padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                            TextButton(onClick = { newGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Start a group") }
                            Text("·", color = Soft)
                            TextButton(onClick = { joinGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Join a group") }
                        }
                    }
                    Spacer(Modifier.height(16.dp))
                }
            }
            itemsIndexed(visible, key = { _, chat -> chat.id }) { index, chat ->
                val chosen = chat.id in selection
                val row: @Composable () -> Unit = {
                    ChatRow(
                        chat, preview, chosen, flagged(chat), prefs.isMarkedUnread(chat.id) && chat.unread == 0,
                        prefs.isPinned(chat.id), prefs.isMuted(chat.id), prefs.draft(chat.id),
                        onClick = {
                            if (selecting && selectable(chat)) selectedRaw = toggled(selection, chat.id).joinToString("\n")
                            else openChat(chat.id)
                        },
                        onLongClick = { if (selectable(chat)) selectedRaw = (if (chosen) selection else selection + chat.id).joinToString("\n") },
                        archiveAction = if (selectable(chat)) ({ archive(listOf(chat.id), !showArchived) }) else null,
                        dismissWaiting = dismissWaiting
                    )
                }
                if (selectable(chat) && !selecting) {
                    val dismiss = rememberSwipeToDismissBoxState(confirmValueChange = {
                        if (it == SwipeToDismissBoxValue.EndToStart) { archive(listOf(chat.id), !showArchived); true } else false
                    })
                    SwipeToDismissBox(dismiss, enableDismissFromStartToEnd = false, backgroundContent = {
                        Box(Modifier.fillMaxSize().background(Blue.copy(alpha = 0.5f), RoundedCornerShape(16.dp)).padding(end = 24.dp), contentAlignment = Alignment.CenterEnd) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Icon(if (showArchived) Icons.Outlined.Unarchive else Icons.Outlined.Archive, null, tint = White)
                                Spacer(Modifier.width(8.dp))
                                Text(if (showArchived) "Unarchive" else "Archive", color = White, style = MaterialTheme.typography.labelLarge)
                            }
                        }
                    }) { Box(Modifier.background(Ink)) { row() } }
                } else row()
                if (index < visible.lastIndex) {
                    HorizontalDivider(
                        color = Surface2.copy(alpha = 0.35f),
                        modifier = Modifier.padding(start = 66.dp)
                    )
                }
            }
            if (visible.isEmpty() && (!pairFirst || filter != "All" || query.isNotBlank() || showArchived)) item {
                val (title, detail) = when {
                    showArchived && query.isBlank() -> "No archived chats" to "Chats you archive wait here. A new message does not bring one back."
                    query.isNotBlank() -> "No chats found" to "Try different words."
                    filter == "Unread" -> "You're all caught up" to "Chats with new messages show up here."
                    filter == "Groups" -> "No groups yet" to (if (hasGroups) "Start a group, or join one by scanning a member's code." else "Groups you start or join show up here.")
                    else -> "No chats here yet" to "Try All or change your search."
                }
                Column(Modifier.fillMaxWidth().padding(vertical = 48.dp)) {
                    Text(title, style = MaterialTheme.typography.titleLarge, color = White)
                    Spacer(Modifier.height(8.dp))
                    Text(detail, color = Soft)
                    if (filter == "Groups" && !showArchived && query.isBlank() && hasGroups) Row(Modifier.padding(top = 8.dp)) {
                        TextButton(onClick = { newGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Start a group") }
                        TextButton(onClick = { joinGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Join a group") }
                    }
                }
            }
        }
        if (selecting) {
            val allPinned = selectionAllPinned(pinnedIds, selection)
            val anyUnread = picked.any(::flagged)
            val anyMuted = selection.any { prefs.isMuted(it) }
            Row(Modifier.fillMaxWidth().background(Color(0xFF0A0D15)).heightIn(min = 64.dp).padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { selectedRaw = "" }) { Icon(Icons.Default.Close, "Cancel selection", tint = White) }
                Text("${selection.size}", style = MaterialTheme.typography.titleLarge, color = White, modifier = Modifier.weight(1f).semantics { contentDescription = "${selection.size} selected" })
                IconButton(onClick = { archive(selection, !showArchived) }) { Icon(if (showArchived) Icons.Outlined.Unarchive else Icons.Outlined.Archive, if (showArchived) "Unarchive" else "Archive", tint = White) }
                if (clearHistory != null) IconButton(onClick = { confirmClear = true }) { Icon(Icons.Outlined.DeleteOutline, "Delete history", tint = White) }
                Box {
                    IconButton(onClick = { muteMenu = true }) { Icon(if (anyMuted) Icons.Outlined.NotificationsOff else Icons.Outlined.NotificationsNone, "Mute", tint = White) }
                    DropdownMenu(muteMenu, { muteMenu = false }, containerColor = Surface2) {
                        MuteFor.entries.forEach { m -> DropdownMenuItem(text = { Text(m.label, color = White) }, onClick = { muteMenu = false; prefs.setMuted(selection, m); selectedRaw = "" }) }
                        if (anyMuted) DropdownMenuItem(text = { Text("Unmute", color = White) }, onClick = { muteMenu = false; prefs.setMuted(selection, null); selectedRaw = "" })
                    }
                }
                if (!showArchived) IconButton(onClick = {
                    if (!prefs.setPinned(selection, !allPinned)) scope.launch { snackbar.showSnackbar("You can pin up to $MaxPinned chats") } else selectedRaw = ""
                }) { Icon(Icons.Outlined.PushPin, if (allPinned) "Unpin" else "Pin", tint = if (allPinned) Lime else White) }
                IconButton(onClick = {
                    if (anyUnread) { picked.filter { it.unread > 0 }.forEach { markRead(it.id) }; prefs.setMarkedUnread(selection, false) } else prefs.setMarkedUnread(selection, true)
                    selectedRaw = ""
                }) { Icon(if (anyUnread) Icons.Outlined.MarkChatRead else Icons.Outlined.MarkChatUnread, if (anyUnread) "Mark as read" else "Mark as unread", tint = White) }
            }
        }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = if (pairFirst) 16.dp else 96.dp, start = 16.dp, end = 16.dp))
        if (confirmClear && clearHistory != null) AlertDialog(
            onDismissRequest = { confirmClear = false },
            containerColor = Surface, titleContentColor = White, textContentColor = Soft,
            title = { Text(if (selection.size == 1) "Delete this chat's history?" else "Delete the history of ${selection.size} chats?") },
            text = { Text("This removes the messages from this phone only. Nobody else is told, and the chats stay in your list.") },
            confirmButton = { TextButton(onClick = { confirmClear = false; clearHistory(selection); selectedRaw = "" }) { Text("Delete history") } },
            dismissButton = { TextButton(onClick = { confirmClear = false }, colors = ButtonDefaults.textButtonColors(contentColor = Soft)) { Text("Cancel") } }
        )
        if (!pairFirst) {
            FloatingActionButton(
                onClick = { if (hasGroups) chooser = true else newChat() },
                shape = RoundedCornerShape(18.dp),
                containerColor = Lime,
                contentColor = Ink,
                elevation = FloatingActionButtonDefaults.elevation(defaultElevation = 4.dp, pressedElevation = 6.dp),
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 24.dp, bottom = 24.dp)
                    .size(58.dp)
            ) {
                Icon(if (hasGroups) Icons.Default.Add else Icons.Outlined.PersonAdd, if (hasGroups) "New chat" else "Add a friend", modifier = Modifier.size(25.dp))
            }
        }
        if (chooser) ModalBottomSheet(onDismissRequest = { chooser = false }, containerColor = Surface, contentColor = White) {
            Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp)) {
                ChooserRow(Icons.Outlined.PersonAdd, "Add a friend", "Scan each other's codes to start a private chat.") { chooser = false; newChat() }
                ChooserRow(Icons.Outlined.GroupAdd, "New group", "Make a group, then invite the second person.") { chooser = false; newGroup?.invoke() }
                ChooserRow(Icons.Outlined.QrCodeScanner, "Join a group", "Scan someone who is already in a group.") { chooser = false; joinGroup?.invoke() }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ChatRow(chat: ChatSummary, preview: Boolean, chosen: Boolean, unread: Boolean, dot: Boolean, pinned: Boolean, muted: Boolean, draft: String,
    onClick: () -> Unit, onLongClick: () -> Unit, archiveAction: (() -> Unit)?, dismissWaiting: (String) -> Unit) {
    val (draftLabel, text) = listSnippet(chat.snippet, if (chat.waiting || chat.removed) "" else draft)
    Row(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .background(if (chosen) Lime.copy(alpha = 0.12f) else Color.Transparent)
            .semantics { selected = chosen; if (archiveAction != null) customActions = listOf(CustomAccessibilityAction("Archive or unarchive") { archiveAction(); true }) }
            .combinedClickable(role = Role.Button, onLongClickLabel = "Select chats", onLongClick = onLongClick, onClick = onClick)
            .padding(vertical = 13.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box {
            YapAvatar(chat.name.takeIf { preview || chat.id.startsWith("secure:") } ?: "", chat.group, size = 52, shape = CircleShape, photo = chat.photo)
            if (chosen) Box(Modifier.align(Alignment.BottomEnd).size(22.dp).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.Check, "Selected", tint = Ink, modifier = Modifier.size(15.dp))
            }
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(chat.name, style = MaterialTheme.typography.titleMedium, color = White, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (pinned) { Spacer(Modifier.width(6.dp)); Icon(Icons.Outlined.PushPin, "Pinned", tint = Soft, modifier = Modifier.size(15.dp)) }
                if (muted) { Spacer(Modifier.width(6.dp)); Icon(Icons.Outlined.NotificationsOff, "Muted", tint = Soft, modifier = Modifier.size(15.dp)) }
                if (chat.time.isNotEmpty()) {
                    Spacer(Modifier.width(8.dp))
                    Text(chat.time, style = MaterialTheme.typography.labelSmall, color = if (unread && !muted) Lime else Soft)
                }
            }
            Spacer(Modifier.height(4.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (draftLabel == null) AnnotatedString(text) else buildAnnotatedString { withStyle(SpanStyle(color = Lime)) { append(draftLabel) }; append(text) },
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (unread) White else Soft,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f)
                )
                if (chat.removed) {
                    Spacer(Modifier.width(10.dp))
                    Text("Removed", style = MaterialTheme.typography.labelMedium, color = Coral,
                        modifier = Modifier.background(Coral.copy(alpha = .14f), RoundedCornerShape(8.dp)).padding(horizontal = 8.dp, vertical = 3.dp))
                }
                if (chat.waiting) {
                    Spacer(Modifier.width(6.dp))
                    TextButton({ dismissWaiting(chat.id.removePrefix("waiting:")) }, Modifier.heightIn(min = 48.dp).semantics { contentDescription = "Dismiss this request" }) { Text("Dismiss", color = Coral) }
                }
                if (chat.unread > 0) {
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.size(24.dp).background(if (muted) Soft else Lime, CircleShape), contentAlignment = Alignment.Center) {
                        Text(chat.unread.toString(), style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold, color = Ink)
                    }
                } else if (dot) {
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.size(14.dp).background(if (muted) Soft else Lime, CircleShape).semantics { contentDescription = "Marked unread" })
                }
            }
        }
    }
}

@Composable
private fun ChooserRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, detail: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).clip(RoundedCornerShape(16.dp)).clickable(role = Role.Button, onClick = onClick).padding(vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).background(Surface2, CircleShape), contentAlignment = Alignment.Center) { Icon(icon, null, tint = Lime, modifier = Modifier.size(22.dp)) }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = White)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = Soft)
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ChatsScreenPreview() {
    YapTheme {
        ChatsScreen(
            chats = previewChats,
            preview = false,
            open = {},
            newChat = {},
            myName = "Alex",
            myColour = Lime,
            myAvatarShape = 5,
            meshLine = "3 phones on mesh",
            meshActive = true
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ChatsScreenFirstRunPreview() {
    YapTheme {
        ChatsScreen(
            chats = emptyList(),
            preview = false,
            open = {},
            newChat = {},
            pairFirst = true,
            myName = "Alex",
            myColour = Lime,
            myAvatarShape = 5,
            meshLine = "Looking for mesh peers",
            meshActive = false
        )
    }
}
