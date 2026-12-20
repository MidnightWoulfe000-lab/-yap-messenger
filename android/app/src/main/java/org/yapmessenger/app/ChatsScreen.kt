package org.yapmessenger.app

import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.lazy.items
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.togetherWith
import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material.icons.outlined.*
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

internal data class ChatSummary(
    val id: String,
    val name: String,
    val snippet: String,
    val time: String = "",
    val unread: Int = 0,
    val group: Boolean = false,
    val photo: androidx.compose.ui.graphics.ImageBitmap? = null,
    /** A group join attempt that has not been answered yet; it can be dismissed from the list. */
    val waiting: Boolean = false,
    /** A group this phone was removed from; it stays listed so it can be removed from this phone. */
    val removed: Boolean = false,
    /** A friend or group restored from a backup that is waiting to reconnect: it cannot be opened yet and has no draft. */
    val reconnecting: Boolean = false,
    /** When the last message was sent or received (milliseconds), zero when there is none. Used to order chats by recent activity. */
    val lastAt: Long = 0
)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
internal fun ChatsScreen(
    chats: List<ChatSummary>,
    preview: Boolean,
    open: (String) -> Unit,
    newChat: () -> Unit,
    pairFirst: Boolean = false,
    newGroup: (() -> Unit)? = null,
    joinGroup: (() -> Unit)? = null,
    myName: String = "",
    myColour: Color = Lime,
    myPhoto: androidx.compose.ui.graphics.ImageBitmap? = null,
    myAvatar: AvatarSpec? = null,
    meshLine: String = "",
    meshActive: Boolean = false,
    openProfile: () -> Unit = {},
    openNetwork: () -> Unit = {},
    /** The Flare tab: shown only when [flareShown], with a dot while there are flares not yet looked at. */
    flareShown: Boolean = false,
    flareDot: Boolean = false,
    openFlare: () -> Unit = {},
    dismissWaiting: (String) -> Unit = {},
    prefs: ChatPrefs = remember { ChatPrefs() },
    clearHistory: ((List<String>) -> Unit)? = null,
    markRead: (String) -> Unit = {}
) {
    var filter by rememberSaveable(preview) { mutableStateOf("All") }
    var query by rememberSaveable(preview) { mutableStateOf("") }
    var searchFocused by remember { mutableStateOf(false) }
    val searchFocusRequester = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    var chooser by rememberSaveable { mutableStateOf(false) }
    // The tab being made or edited: "" for a new one, a tab id to edit, null when the editor is closed.
    var editingTab by rememberSaveable { mutableStateOf<String?>(null) }
    val customTabs = prefs.customTabs()
    LaunchedEffect(customTabs, filter) { if (filter.startsWith("tab:") && customTabs.none { "tab:${it.id}" == filter }) filter = "All" }
    val hasGroups = !preview && newGroup != null && joinGroup != null
    var showArchived by rememberSaveable(preview) { mutableStateOf(false) }
    var selectedRaw by rememberSaveable(preview) { mutableStateOf("") }
    var confirmClear by remember { mutableStateOf(false) }
    var muteMenu by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val motion = yapMotionAllowed()
    val archivedIds = prefs.archivedIds()
    val pinnedIds = prefs.pinnedIds()
    val archivedChats = archivedList(chats, archivedIds)
    fun flagged(c: ChatSummary) = c.unread > 0 || prefs.isMarkedUnread(c.id)
    fun matches(c: ChatSummary) = query.isBlank() || c.name.contains(query, true) || c.snippet.contains(query, true)
    val visible = if (showArchived) archivedChats.filter(::matches)
    else mainList(chats, archivedIds, pinnedIds).filter {
        val filterOk = when (filter) {
            "Groups" -> it.group
            "Unread" -> flagged(it)
            "Favourites" -> prefs.isPinned(it.id)
            else -> if (filter.startsWith("tab:")) customTabs.firstOrNull { t -> "tab:${t.id}" == filter }?.chats?.contains(it.id) == true else true
        }
        filterOk && matches(it)
    }
    val selection = selectedRaw.split("\n").filter { id -> id.isNotEmpty() && chats.any { it.id == id && selectable(it) } }
    val selecting = selection.isNotEmpty()
    val picked = chats.filter { it.id in selection }
    val tabs = listOf("All", "Unread", "Favourites", "Groups") + customTabs.map { "tab:${it.id}" }
    fun tabLabel(key: String) = customTabs.firstOrNull { "tab:${it.id}" == key }?.name ?: key
    val totalUnread = chats.sumOf { it.unread }
    fun archive(ids: List<String>, on: Boolean) {
        prefs.setArchived(ids, on)
        selectedRaw = ""
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            val label = (if (ids.size == 1) "Chat " else "${ids.size} chats ") + if (on) "archived" else "moved back"
            if (snackbar.showSnackbar(label, "Undo", duration = SnackbarDuration.Short) == SnackbarResult.ActionPerformed) prefs.setArchived(ids, !on)
        }
    }
    fun openChat(id: String) {
        prefs.setMarkedUnread(listOf(id), false)
        open(id)
    }
    BackHandler(enabled = selecting || showArchived) { if (selecting) selectedRaw = "" else showArchived = false }
    val rtl = androidx.compose.ui.platform.LocalLayoutDirection.current == androidx.compose.ui.unit.LayoutDirection.Rtl
    val swipe = Modifier.pointerInput(filter, rtl) {
        var dx = 0f
        detectHorizontalDragGestures(onDragStart = { dx = 0f }, onDragEnd = {
            val step = if (dx < -120f) 1 else if (dx > 120f) -1 else 0
            val next = tabs.indexOf(filter) + if (rtl) -step else step
            if (step != 0 && next in tabs.indices) filter = tabs[next]
        }) { _, amount -> dx += amount }
    }

    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {

        Column(Modifier.fillMaxSize()) {
            // Dark top stage: Wordmark, Mesh activity pill, Profile avatar on top right
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 20.dp, end = 16.dp, top = 10.dp, bottom = 10.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(Modifier.weight(1f)) {
                    Wordmark(46.dp)
                }
                if (!showArchived && flareShown) {
                    Box(Modifier.size(48.dp)) {
                        Surface(
                            onClick = openFlare,
                            shape = CircleShape,
                            color = YapSheetPalette.StageCard,
                            modifier = Modifier.size(48.dp).border(1.dp, if (flareDot) Lime.copy(alpha = 0.45f) else YapSheetPalette.StageBorder, CircleShape)
                        ) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                Icon(
                                    Icons.Outlined.Bolt,
                                    contentDescription = if (flareDot) "Flare, new flares" else "Flare",
                                    tint = if (flareDot) Lime else YapSheetPalette.StageMuted,
                                    modifier = Modifier.size(24.dp)
                                )
                            }
                        }
                        if (flareDot) Box(Modifier.align(Alignment.TopEnd).padding(top = 2.dp, end = 2.dp).size(10.dp).clip(CircleShape).background(Coral).testTag("flare-dot"))
                    }
                    Spacer(Modifier.width(6.dp))
                }
                if (!showArchived) {
                    val statusLine = if (preview) "3 sample devices" else meshLine
                    val meshDescription = "Mesh activity: " + (if (statusLine.isNotBlank()) statusLine else if (meshActive) "mesh is on" else "mesh is off")
                    Surface(
                        onClick = openNetwork,
                        shape = CircleShape,
                        color = YapSheetPalette.StageCard,
                        modifier = Modifier
                            .size(48.dp)
                            .border(
                                1.dp,
                                if (meshActive) Lime.copy(alpha = 0.45f) else YapSheetPalette.StageBorder,
                                CircleShape
                            )
                    ) {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            Icon(
                                Icons.Default.Hub,
                                contentDescription = meshDescription,
                                tint = if (meshActive) Lime else YapSheetPalette.StageMuted,
                                modifier = Modifier.size(24.dp)
                            )
                        }
                    }
                }
                if (!preview) {
                    Spacer(Modifier.width(6.dp))
                    Box(
                        Modifier.size(48.dp)
                            .semantics { contentDescription = "Settings" }
                            .clickable(onClickLabel = "Settings", role = Role.Button, onClick = openProfile),
                        contentAlignment = Alignment.CenterEnd
                    ) {
                        YapAvatar(myName, size = 38, tint = myColour, shape = CircleShape, photo = myPhoto, avatar = myAvatar)
                    }
                }
            }

            // Rounded sheet below
            YapSheetSurface(showHandle = false, rise = false, modifier = Modifier.weight(1f)) {
                Column(Modifier.fillMaxSize()) {
                    AnimatedContent(showArchived, transitionSpec = {
                        if (motion) YapMotion.siblingIn() togetherWith YapMotion.siblingOut() else EnterTransition.None togetherWith ExitTransition.None
                    }, label = "archived header") { archivedShown -> Column {
                    if (archivedShown) {
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 8.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            IconButton(onClick = { showArchived = false; selectedRaw = "" }) {
                                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to chats", tint = YapSheetPalette.SheetInk)
                            }
                            Text(
                                "Archived (${archivedChats.size})",
                                style = MaterialTheme.typography.titleLarge,
                                color = YapSheetPalette.SheetInk,
                                modifier = Modifier.semantics { heading() }
                            )
                        }
                        HorizontalDivider(color = YapSheetPalette.SheetDivider)
                    } else {
                        // Always-visible WhatsApp-style pill search bar
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 18.dp, end = 18.dp, top = 16.dp, bottom = 10.dp)
                                .height(48.dp)
                                .clip(YapShapes.Medium)
                                .background(YapSheetPalette.PillIdleBg)
                                .clickable { searchFocusRequester.requestFocus() }
                                .padding(start = if (query.isNotEmpty()) 4.dp else 14.dp, end = 6.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            if (query.isNotEmpty()) {
                                IconButton(
                                    onClick = {
                                        query = ""
                                        focusManager.clearFocus()
                                    },
                                    modifier = Modifier.size(40.dp)
                                ) {
                                    Icon(
                                        Icons.AutoMirrored.Filled.ArrowBack,
                                        contentDescription = "Exit search",
                                        tint = YapSheetPalette.SheetInk,
                                        modifier = Modifier.size(20.dp)
                                    )
                                }
                            } else {
                                Box(
                                    modifier = Modifier
                                        .size(32.dp)
                                        .semantics { contentDescription = "Search chats" }
                                        .clickable(role = Role.Button) { searchFocusRequester.requestFocus() },
                                    contentAlignment = Alignment.Center
                                ) {
                                    Icon(
                                        Icons.Rounded.Search,
                                        contentDescription = null,
                                        tint = YapSheetPalette.SheetMuted,
                                        modifier = Modifier.size(20.dp)
                                    )
                                }
                                Spacer(Modifier.width(6.dp))
                            }
                            Box(
                                modifier = Modifier.weight(1f),
                                contentAlignment = Alignment.CenterStart
                            ) {
                                if (query.isEmpty()) {
                                    Text(
                                        text = "Search…",
                                        color = YapSheetPalette.SheetMuted,
                                        style = MaterialTheme.typography.bodyLarge
                                    )
                                }
                                BasicTextField(
                                    value = query,
                                    onValueChange = { query = it },
                                    singleLine = true,
                                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                                    textStyle = MaterialTheme.typography.bodyLarge.copy(
                                        color = YapSheetPalette.SheetInk,
                                        fontFamily = YapFont
                                    ),
                                    cursorBrush = SolidColor(YapSheetPalette.PillActiveText),
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .focusRequester(searchFocusRequester)
                                        .onFocusChanged { searchFocused = it.isFocused }
                                )
                            }
                            if (query.isNotEmpty() || searchFocused) {
                                IconButton(
                                    onClick = {
                                        query = ""
                                        focusManager.clearFocus()
                                    },
                                    modifier = Modifier.size(40.dp)
                                ) {
                                    Icon(
                                        Icons.Rounded.Close,
                                        contentDescription = "Clear search",
                                        tint = YapSheetPalette.SheetMuted,
                                        modifier = Modifier.size(18.dp)
                                    )
                                }
                            }
                        }

                        // Pill filter row. Choosing one of your own tabs (they sit at the end) scrolls it into view.
                        val pillScroll = rememberScrollState()
                        LaunchedEffect(filter) { if (filter.startsWith("tab:")) pillScroll.animateScrollTo(pillScroll.maxValue) }
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(pillScroll)
                                .padding(start = 18.dp, end = 18.dp, bottom = 10.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            tabs.forEach { label ->
                                val on = filter == label
                                Row(
                                    modifier = Modifier
                                        .heightIn(min = 38.dp)
                                        .clip(YapShapes.Small)
                                        .background(animateColorAsState(if (on) YapSheetPalette.PillActiveBg else YapSheetPalette.PillIdleBg, if (motion) YapMotion.press() else androidx.compose.animation.core.snap(), label = "pill").value)
                                        .then(
                                            if (label.startsWith("tab:")) Modifier.combinedClickable(
                                                role = Role.Tab, onLongClickLabel = "Edit this tab",
                                                onLongClick = { editingTab = label.removePrefix("tab:") }, onClick = { filter = label }
                                            ).semantics { selected = on }
                                            else Modifier.selectable(on, role = Role.Tab, onClick = { filter = label })
                                        )
                                        .padding(horizontal = 16.dp, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(5.dp)
                                ) {
                                    Text(
                                        text = tabLabel(label),
                                        color = if (on) YapSheetPalette.PillActiveText else YapSheetPalette.PillIdleText,
                                        style = MaterialTheme.typography.labelLarge,
                                        fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium
                                    )
                                    if (label == "Unread" && totalUnread > 0) {
                                        Text(
                                            text = "$totalUnread",
                                            color = if (on) YapSheetPalette.PillActiveText else YapSheetPalette.PillIdleText,
                                            style = MaterialTheme.typography.labelSmall,
                                            fontWeight = FontWeight.Bold
                                        )
                                    }
                                }
                            }
                            Box(
                                modifier = Modifier
                                    .size(38.dp)
                                    .clip(CircleShape)
                                    .background(YapSheetPalette.PillIdleBg)
                                    .clickable(role = Role.Button) { editingTab = "" },
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(
                                    Icons.Rounded.Add,
                                    contentDescription = "Make a tab",
                                    tint = YapSheetPalette.PillIdleText,
                                    modifier = Modifier.size(19.dp)
                                )
                            }
                        }
                    } } }

                    LazyColumn(
                        modifier = Modifier.fillMaxSize().then(swipe),
                        contentPadding = PaddingValues(bottom = if (pairFirst) 24.dp else 96.dp)
                    ) {
                        if (!showArchived && archivedChats.isNotEmpty() && filter == "All" && query.isBlank()) {
                            item(key = "archived-row") {
                                Row(
                                    Modifier.fillMaxWidth()
                                        .heightIn(min = 54.dp)
                                        .clickable(onClickLabel = "Open archived chats", role = Role.Button) {
                                            showArchived = true
                                            selectedRaw = ""
                                        }
                                        .padding(horizontal = 18.dp, vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    Box(
                                        Modifier.size(38.dp).clip(CircleShape).background(YapSheetPalette.SheetSurface),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        Icon(Icons.Outlined.Archive, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(19.dp))
                                    }
                                    Spacer(Modifier.width(14.dp))
                                    Text(
                                        "Archived (${archivedChats.size})",
                                        style = MaterialTheme.typography.titleSmall,
                                        color = YapSheetPalette.SheetInk,
                                        modifier = Modifier.weight(1f)
                                    )
                                    Icon(Icons.Default.ChevronRight, null, tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(20.dp))
                                }
                                HorizontalDivider(
                                    modifier = Modifier.padding(start = 70.dp, end = 18.dp),
                                    color = YapSheetPalette.SheetDivider
                                )
                            }
                        }

                        if (pairFirst && !showArchived && filter == "All" && query.isBlank()) {
                            item(key = "first-run") {
                                Column(
                                    Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 32.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(64.dp)
                                            .clip(CircleShape)
                                            .background(YapSheetPalette.PillActiveBg),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        Icon(Icons.Outlined.PersonAdd, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(30.dp))
                                    }
                                    Spacer(Modifier.height(14.dp))
                                    Text(
                                        "Add your first friend",
                                        color = YapSheetPalette.SheetInk,
                                        style = MaterialTheme.typography.headlineSmall,
                                        fontWeight = FontWeight.Bold,
                                        textAlign = TextAlign.Center
                                    )
                                    Text(
                                        "Meet in person and hold your phones back to back. No NFC? Show your code and scan theirs instead. Then you can chat securely.",
                                        color = YapSheetPalette.SheetMuted,
                                        style = MaterialTheme.typography.bodyMedium,
                                        textAlign = TextAlign.Center,
                                        modifier = Modifier.padding(top = 8.dp, start = 8.dp, end = 8.dp)
                                    )
                                    Spacer(Modifier.height(20.dp))
                                    YapSheetPrimaryButton(
                                        label = "Add a friend",
                                        icon = Icons.Outlined.PersonAdd,
                                        onClick = newChat
                                    )
                                    if (hasGroups) {
                                        Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                                            TextButton(onClick = { newGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) {
                                                Text("Start a group", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                            }
                                            Text("·", color = YapSheetPalette.SheetMuted)
                                            TextButton(onClick = { joinGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) {
                                                Text("Join a group", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        itemsIndexed(visible, key = { _, chat -> chat.id }) { _, chat ->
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
                                SwipeToDismissBox(dismiss, modifier = yapAnimateItem(), enableDismissFromStartToEnd = false, backgroundContent = {
                                    Box(
                                        Modifier.fillMaxSize().background(YapSheetPalette.CobaltSoft).padding(end = 24.dp),
                                        contentAlignment = Alignment.CenterEnd
                                    ) {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            Icon(
                                                if (showArchived) Icons.Outlined.Unarchive else Icons.Outlined.Archive,
                                                null,
                                                tint = YapSheetPalette.SheetCobalt
                                            )
                                            Spacer(Modifier.width(8.dp))
                                            Text(
                                                if (showArchived) "Unarchive" else "Archive",
                                                color = YapSheetPalette.SheetCobalt,
                                                style = MaterialTheme.typography.labelLarge
                                            )
                                        }
                                    }
                                }) { Box(Modifier.background(YapSheetPalette.SheetWhite)) { row() } }
                            } else Box(yapAnimateItem()) { row() }
                        }

                        if (visible.isEmpty() && (!pairFirst || filter != "All" || query.isNotBlank() || showArchived)) {
                            item(key = "empty-filtered") {
                                val (title, detail) = when {
                                    showArchived && query.isBlank() -> "No archived chats" to "Chats you archive wait here. A new message does not bring one back."
                                    query.isNotBlank() -> "No chats found" to "Try different words."
                                    filter == "Unread" -> "You're all caught up" to "Chats with new messages show up here."
                                    filter == "Favourites" -> "No favourite chats" to "Long-press a chat and pin it to keep your favourites here."
                                    filter.startsWith("tab:") -> "Nothing in ${tabLabel(filter)} yet" to "Long-press the tab to choose its chats."
                                    filter == "Groups" -> "No groups yet" to (if (hasGroups) "Start a group, or join one in person." else "Groups you start or join show up here.")
                                    else -> "No chats here yet" to "Try All or change your search."
                                }
                                Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 48.dp)) {
                                    Text(title, style = MaterialTheme.typography.titleLarge, color = YapSheetPalette.SheetInk)
                                    Spacer(Modifier.height(8.dp))
                                    Text(detail, color = YapSheetPalette.SheetMuted)
                                    if (filter == "Groups" && !showArchived && query.isBlank() && hasGroups) {
                                        Row(Modifier.padding(top = 8.dp)) {
                                            TextButton(onClick = { newGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) {
                                                Text("Start a group", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                            }
                                            TextButton(onClick = { joinGroup?.invoke() }, modifier = Modifier.heightIn(min = 48.dp)) {
                                                Text("Join a group", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if (selecting) {
            val allPinned = selectionAllPinned(pinnedIds, selection)
            val anyUnread = picked.any(::flagged)
            val anyMuted = selection.any { prefs.isMuted(it) }
            Row(
                Modifier.fillMaxWidth()
                    .background(YapSheetPalette.StageInk)
                    .heightIn(min = 66.dp)
                    .padding(horizontal = 4.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(onClick = { selectedRaw = "" }) { Icon(Icons.Default.Close, "Cancel selection", tint = YapSheetPalette.StageText) }
                Text(
                    "${selection.size}",
                    style = MaterialTheme.typography.titleLarge,
                    color = YapSheetPalette.StageText,
                    modifier = Modifier.weight(1f).semantics { contentDescription = "${selection.size} selected" }
                )
                IconButton(onClick = { archive(selection, !showArchived) }) {
                    Icon(if (showArchived) Icons.Outlined.Unarchive else Icons.Outlined.Archive, if (showArchived) "Unarchive" else "Archive", tint = YapSheetPalette.StageText)
                }
                if (clearHistory != null) IconButton(onClick = { confirmClear = true }) {
                    Icon(Icons.Outlined.DeleteOutline, "Delete history", tint = YapSheetPalette.StageText)
                }
                Box {
                    IconButton(onClick = { muteMenu = true }) {
                        Icon(if (anyMuted) Icons.Outlined.NotificationsOff else Icons.Outlined.NotificationsNone, "Mute", tint = YapSheetPalette.StageText)
                    }
                    DropdownMenu(muteMenu, { muteMenu = false }, containerColor = YapSheetPalette.SheetWhite) {
                        MuteFor.entries.forEach { m ->
                            DropdownMenuItem(text = { Text(m.label, color = YapSheetPalette.SheetInk) }, onClick = { muteMenu = false; prefs.setMuted(selection, m); selectedRaw = "" })
                        }
                        if (anyMuted) DropdownMenuItem(text = { Text("Unmute", color = YapSheetPalette.SheetInk) }, onClick = { muteMenu = false; prefs.setMuted(selection, null); selectedRaw = "" })
                    }
                }
                if (!showArchived) IconButton(onClick = {
                    if (!prefs.setPinned(selection, !allPinned)) scope.launch { snackbar.showSnackbar("You can pin up to $MaxPinned chats") } else selectedRaw = ""
                }) { Icon(Icons.Outlined.PushPin, if (allPinned) "Unpin" else "Pin", tint = if (allPinned) Lime else YapSheetPalette.StageText) }
                IconButton(onClick = {
                    if (anyUnread) { picked.filter { it.unread > 0 }.forEach { markRead(it.id) }; prefs.setMarkedUnread(selection, false) } else prefs.setMarkedUnread(selection, true)
                    selectedRaw = ""
                }) { Icon(if (anyUnread) Icons.Outlined.MarkChatRead else Icons.Outlined.MarkChatUnread, if (anyUnread) "Mark as read" else "Mark as unread", tint = YapSheetPalette.StageText) }
            }
        }

        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = if (pairFirst) 16.dp else 96.dp, start = 16.dp, end = 16.dp))

        if (confirmClear && clearHistory != null) AlertDialog(
            onDismissRequest = { confirmClear = false },
            containerColor = YapSheetPalette.SheetWhite,
            titleContentColor = YapSheetPalette.SheetInk,
            textContentColor = YapSheetPalette.SheetMuted,
            title = { Text(if (selection.size == 1) "Delete this chat's history?" else "Delete the history of ${selection.size} chats?") },
            text = { Text("This removes the messages from this phone only. Nobody else is told, and the chats stay in your list.") },
            confirmButton = {
                TextButton(onClick = { confirmClear = false; clearHistory(selection); selectedRaw = "" }) {
                    Text("Delete history", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmClear = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
            }
        )

        if (!pairFirst) {
            // The round + opens its choices right above it; the list dims behind them.
            if (hasGroups) {
                BackHandler(enabled = chooser) { chooser = false }
                AnimatedVisibility(chooser, enter = YapMotion.enterOr(motion) { YapMotion.scrimIn() }, exit = YapMotion.exitOr(motion) { YapMotion.scrimOut() }) {
                    Box(
                        Modifier.fillMaxSize().background(Color.Black.copy(alpha = YapMotion.ScrimAlpha))
                            .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClickLabel = "Close") { chooser = false }
                    )
                }
                Column(
                    Modifier.align(Alignment.BottomEnd).padding(end = 22.dp, bottom = 22.dp + 58.dp + 14.dp),
                    horizontalAlignment = Alignment.End,
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    val choices = listOf(
                        Triple("Join a group", Icons.Outlined.QrCodeScanner) { joinGroup?.invoke() },
                        Triple("New group", Icons.Outlined.GroupAdd) { newGroup?.invoke() },
                        Triple("Add a friend", Icons.Outlined.PersonAdd, newChat)
                    )
                    choices.forEachIndexed { i, (label, icon, go) ->
                        // The nearest choice appears first, so they rise out of the button one after another.
                        val order = choices.size - 1 - i
                        AnimatedVisibility(
                            chooser,
                            enter = YapMotion.enterOr(motion) { YapMotion.menuIn(order) },
                            exit = YapMotion.exitOr(motion) { YapMotion.menuOut() }
                        ) {
                            Row(
                                Modifier.heightIn(min = 48.dp).clip(YapShapes.Medium).background(YapSheetPalette.SheetWhite)
                                    .clickable(role = Role.Button) { chooser = false; go() }
                                    .padding(start = 18.dp, end = 14.dp, top = 12.dp, bottom = 12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp)
                            ) {
                                Text(label, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold)
                                Icon(icon, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(20.dp))
                            }
                        }
                    }
                }
            }
            val turn by animateFloatAsState(if (chooser) 45f else 0f, if (motion) YapMotion.press() else androidx.compose.animation.core.snap(), label = "fabTurn")
            FloatingActionButton(
                onClick = { if (hasGroups) chooser = !chooser else newChat() },
                shape = YapShapes.Medium,
                containerColor = Lime,
                contentColor = Ink,
                elevation = FloatingActionButtonDefaults.elevation(defaultElevation = 4.dp, pressedElevation = 6.dp),
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .padding(end = 22.dp, bottom = 22.dp)
                    .size(58.dp)
            ) {
                Icon(
                    if (hasGroups) Icons.Default.Add else Icons.Outlined.PersonAdd,
                    if (!hasGroups) "Add a friend" else if (chooser) "Close" else "New chat",
                    modifier = Modifier.size(25.dp).graphicsLayer { rotationZ = turn }
                )
            }
        }

        editingTab?.let { editing ->
            val existing = customTabs.firstOrNull { it.id == editing }
            TabEditor(
                existing = existing,
                chats = chats.filter { selectable(it) },
                onSave = { name, ids -> val id = prefs.saveTab(existing?.id, name, ids); editingTab = null; filter = "tab:$id" },
                onDelete = existing?.let { { prefs.deleteTab(it.id); editingTab = null; filter = "All" } },
                onDismiss = { editingTab = null }
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ChatRow(
    chat: ChatSummary,
    preview: Boolean,
    chosen: Boolean,
    unread: Boolean,
    dot: Boolean,
    pinned: Boolean,
    muted: Boolean,
    draft: String,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    archiveAction: (() -> Unit)?,
    dismissWaiting: (String) -> Unit
) {
    val (draftLabel, text) = listSnippet(chat.snippet, if (chat.waiting || chat.removed || chat.reconnecting) "" else draft)
    Row(
        Modifier.fillMaxWidth()
            .background(if (chosen) YapSheetPalette.PillActiveBg else Color.Transparent)
            .semantics { selected = chosen; if (archiveAction != null) customActions = listOf(CustomAccessibilityAction("Archive or unarchive") { archiveAction(); true }) }
            .combinedClickable(role = Role.Button, onLongClickLabel = "Select chats", onLongClick = onLongClick, onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(Modifier.sharedAvatar(chat.id)) {
            YapAvatar(chat.name.takeIf { preview || chat.id.startsWith("secure:") } ?: "", chat.group, size = 52, shape = CircleShape, photo = chat.photo)
            if (chosen) Box(Modifier.align(Alignment.BottomEnd).size(20.dp).background(Lime, CircleShape), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.Check, "Selected", tint = Ink, modifier = Modifier.size(14.dp))
            }
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    chat.name,
                    style = MaterialTheme.typography.titleMedium,
                    color = YapSheetPalette.SheetInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f)
                )
                if (pinned) { Spacer(Modifier.width(6.dp)); Icon(Icons.Outlined.PushPin, "Pinned", tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(15.dp)) }
                if (muted) { Spacer(Modifier.width(6.dp)); Icon(Icons.Outlined.NotificationsOff, "Muted", tint = YapSheetPalette.SheetMuted, modifier = Modifier.size(15.dp)) }
                if (chat.time.isNotEmpty()) {
                    Spacer(Modifier.width(8.dp))
                    Text(
                        chat.time,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (unread && !muted) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted
                    )
                }
            }
            Spacer(Modifier.height(5.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (draftLabel == null) AnnotatedString(text)
                    else buildAnnotatedString {
                        withStyle(SpanStyle(color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)) { append(draftLabel) }
                        append(text)
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (unread) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
                    fontWeight = if (unread) FontWeight.Medium else FontWeight.Normal,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f)
                )
                if (chat.removed) {
                    Spacer(Modifier.width(10.dp))
                    Text(
                        "Removed",
                        style = MaterialTheme.typography.labelMedium,
                        color = YapSheetPalette.SheetDanger,
                        modifier = Modifier.background(Coral.copy(alpha = .14f), YapShapes.XSmall).padding(horizontal = 8.dp, vertical = 3.dp)
                    )
                }
                if (chat.waiting) {
                    Spacer(Modifier.width(6.dp))
                    TextButton(
                        { dismissWaiting(chat.id.removePrefix("waiting:")) },
                        Modifier.heightIn(min = 48.dp).semantics { contentDescription = "Dismiss this request" }
                    ) { Text("Dismiss", color = YapSheetPalette.SheetDanger) }
                }
                if (chat.unread > 0) {
                    Spacer(Modifier.width(10.dp))
                    Box(
                        Modifier.height(22.dp).widthIn(min = 22.dp).background(if (muted) YapSheetPalette.SheetMuted else Lime, CircleShape).padding(horizontal = 6.dp),
                        contentAlignment = Alignment.Center
                    ) {
                        Text(chat.unread.toString(), style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold, color = Ink)
                    }
                } else if (dot) {
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.size(12.dp).background(if (muted) YapSheetPalette.SheetMuted else Lime, CircleShape).semantics { contentDescription = "Marked unread" })
                }
            }
        }
    }
}

/** Making or editing one of the person's own tabs: a name and the chats in it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TabEditor(existing: ChatTab?, chats: List<ChatSummary>, onSave: (String, List<String>) -> Unit, onDelete: (() -> Unit)?, onDismiss: () -> Unit) {
    var name by rememberSaveable { mutableStateOf(existing?.name.orEmpty()) }
    var chosen by rememberSaveable { mutableStateOf(existing?.chats.orEmpty().joinToString(",")) }
    val picked = chosen.split(",").filter { it.isNotEmpty() }.toSet()
    YapBottomSheet(if (existing == null) "New tab" else "Edit tab", onDismiss, resizable = false) { close ->
        Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 24.dp)) {
            Text(if (existing == null) "New tab" else "Edit tab", style = MaterialTheme.typography.titleLarge, color = YapSheetPalette.SheetInk)
            Spacer(Modifier.height(12.dp))
            OutlinedTextField(
                value = name, onValueChange = { name = it.take(MaxTabName) }, singleLine = true,
                label = { Text("Tab name") }, placeholder = { Text("Family, Work, Climbing…") },
                modifier = Modifier.fillMaxWidth()
            )
            Spacer(Modifier.height(12.dp))
            Text("Chats in this tab", style = MaterialTheme.typography.labelLarge, color = YapSheetPalette.SheetMuted)
            LazyColumn(Modifier.heightIn(max = 340.dp)) {
                items(chats, key = { it.id }) { chat ->
                    val on = chat.id in picked
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 56.dp).clip(YapShapes.Small)
                            .toggleable(on, role = Role.Checkbox) { chosen = (if (it) picked + chat.id else picked - chat.id).joinToString(",") }
                            .padding(horizontal = 4.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        YapAvatar(chat.name, chat.group, size = 38, shape = CircleShape, photo = chat.photo)
                        Spacer(Modifier.width(12.dp))
                        Text(chat.name, Modifier.weight(1f), color = YapSheetPalette.SheetInk, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Checkbox(on, onCheckedChange = null, colors = CheckboxDefaults.colors(checkedColor = Lime, checkmarkColor = Ink))
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
            YapSheetPrimaryButton(label = if (existing == null) "Make tab" else "Save", onClick = { if (name.isNotBlank()) close { onSave(name, picked.toList()) } }, enabled = name.isNotBlank())
            if (onDelete != null) TextButton(onClick = { close(onDelete) }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                Text("Delete tab", color = YapSheetPalette.SheetDanger)
            }
        }
    }
}

@Composable
private fun ChooserRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, detail: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).clip(YapShapes.Medium).clickable(role = Role.Button, onClick = onClick).padding(vertical = 10.dp, horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(Modifier.size(44.dp).background(YapSheetPalette.PillActiveBg, CircleShape), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(22.dp))
        }
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = YapSheetPalette.SheetInk)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = YapSheetPalette.SheetMuted)
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun ChatsScreenPreview() {
    YapTheme {
        ChatsScreen(
            chats = listOf(
                ChatSummary("secure:ravi", "Ravi", "Meeting at the café?", "2:28 pm", photo = sampleAvatarPhoto(3)),
                ChatSummary("group:anfield", "Anfield Crew", "See you at 6.", "2:14 pm", unread = 3, group = true),
                ChatSummary("secure:maya", "Maya", "route_map.pdf", "1:03 pm", photo = sampleAvatarPhoto(4)),
                ChatSummary("group:design", "Design Circle", "Updated the layout.", "Yesterday", group = true),
                ChatSummary("waiting:cycling", "Waiting to be let in", "Your request was sent. The group appears here when you are let in.", "Tue", group = true, waiting = true)
            ),
            preview = false,
            open = {},
            newChat = {},
            newGroup = {},
            joinGroup = {},
            myName = "Alex",
            myColour = Lime,
            myAvatar = SampleAvatars[2],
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
            newGroup = {},
            joinGroup = {},
            pairFirst = true,
            myName = "Alex",
            myColour = Lime,
            myAvatar = SampleAvatars[2],
            meshLine = "Looking for mesh peers",
            meshActive = false
        )
    }
}
