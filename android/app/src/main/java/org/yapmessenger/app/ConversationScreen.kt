package org.yapmessenger.app

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.automirrored.outlined.Reply
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.*
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** The line under a real group's name: its member count from the log, and whether this phone can send. */
internal fun groupSubtitle(members: Int?, canSend: Boolean): String {
    val count = members?.let { "$it member" + if (it == 1) "" else "s" }
    return listOfNotNull(count, if (canSend) "End-to-end encrypted" else "You are not a member").joinToString(" · ")
}

@Composable
internal fun ConversationScreen(
    chat: ChatSummary,
    messages: List<ChatMessage>,
    preview: Boolean,
    draft: String,
    onDraft: (String) -> Unit,
    pending: Boolean,
    status: String,
    send: () -> Unit,
    back: () -> Unit,
    controls: () -> Unit,
    group: () -> Unit,
    details: (Long) -> Unit,
    maxBytes: Int = 4096,
    sendEnabled: Boolean = true,
    secure: Boolean = false,
    images: Map<String, ImageBitmap> = emptyMap(),
    onPhoto: (() -> Unit)? = null,
    groupMembers: Int? = null,
    onDelete: ((ChatMessage) -> Unit)? = null,
    muted: Boolean = false,
    onToggleMute: (() -> Unit)? = null,
    openNetwork: (() -> Unit)? = null,
    replyTo: ReplyTarget? = null,
    onReplyChange: (ReplyTarget?) -> Unit = {},
    onReact: ((ChatMessage, String) -> Unit)? = null,
    onForward: ((List<ChatMessage>) -> Unit)? = null,
    /** A picture handed over by the keyboard (its GIF or sticker button): the address and the type it announced. Null where nothing can be sent. */
    onPicture: ((android.net.Uri, List<String>) -> Unit)? = null,
    /** What the paperclip and the camera button do. Null where nothing can be sent (and in the design preview). */
    attach: AttachChoices? = null,
    /** Shown above the message field while something is being prepared for sending, such as "Preparing GIF…". */
    busyNote: String? = null,
    /** Drawn over the whole chat screen (the camera's photo preview). */
    overlay: @Composable BoxScope.() -> Unit = {}
) {
    var attachOpen by rememberSaveable { mutableStateOf(false) }
    val listState = rememberLazyListState()
    var viewing by remember { mutableStateOf<ImageBitmap?>(null) }
    viewing?.let { PhotoViewer(it) { viewing = null } }
    val scope = rememberCoroutineScope()
    var chosen by remember { mutableStateOf(setOf<Long>()) }
    var confirmDelete by remember { mutableStateOf(false) }
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var matchAt by remember { mutableIntStateOf(0) }
    var stageExpanded by rememberSaveable { mutableStateOf(false) }
    val matches = remember(messages, query) { searchMatches(messages, query) }
    // Day separators come from each message's own time and the phone's local midnight, in one-to-one chats and groups alike.
    val zone = remember { java.time.ZoneId.systemDefault() }
    val today = java.time.LocalDate.now(zone)
    val rows = remember(messages, today) { withDaySeparators(messages, today, zone, java.util.Locale.getDefault()) }
    val messageIndex = remember(messages) { messages.withIndex().associate { it.value.id to it.index } }
    val rowOf = remember(rows) { rows.withIndex().mapNotNull { (at, row) -> (row as? ConversationRow.Message)?.let { it.message.id to at } }.toMap() }
    val dayOf = remember(messages) { messages.map { if (it.createdAt > 0) localDay(it.createdAt, zone) else null } }
    val selecting = chosen.isNotEmpty()
    val single = messages.firstOrNull { it.id in chosen && !it.notice }.takeIf { chosen.size == 1 }
    var pickerOpen by remember { mutableStateOf(false) }
    // Where the selected message is on screen (window coordinates), so the emoji row can sit next to it.
    var anchor by remember { mutableStateOf<Pair<Long, androidx.compose.ui.geometry.Rect>?>(null) }
    var listOrigin by remember { mutableStateOf(Offset.Zero) }
    val composerFocus = remember { FocusRequester() }
    val keyboardController = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    // Answering a message (a swipe, or Reply in the bar) puts the cursor in the message field with the keyboard up.
    LaunchedEffect(replyTo?.msgId) {
        if (replyTo != null && !preview) {
            kotlinx.coroutines.delay(60)
            runCatching { composerFocus.requestFocus() }
            keyboardController?.show()
        }
    }
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current

    BackHandler(enabled = selecting || searching || stageExpanded) {
        when {
            selecting -> chosen = emptySet()
            searching -> { searching = false; query = "" }
            stageExpanded -> stageExpanded = false
        }
    }

    var followBottom by remember { mutableStateOf(true) }
    LaunchedEffect(listState) { snapshotFlow { listState.isScrollInProgress }.drop(1).collect { if (!it) followBottom = !listState.canScrollForward } }
    var seen by remember { mutableIntStateOf(messages.size) }
    LaunchedEffect(messages.size, pending) {
        if (messages.isNotEmpty() && (followBottom || messages.last().mine)) { listState.scrollToItem(rows.size); followBottom = true }
    }
    LaunchedEffect(messages.size, followBottom) { if (followBottom) seen = messages.size }
    val fresh = newSince(messages, seen)
    val awayFromBottom by remember { derivedStateOf { listState.canScrollForward } }
    LaunchedEffect(matches) { matchAt = matches.lastIndex.coerceAtLeast(0); matches.getOrNull(matchAt)?.let { listState.scrollToItem(rowOf[messages[it].id] ?: 0) } }
    fun step(up: Boolean) {
        if (matches.isEmpty()) return
        matchAt = stepMatch(matchAt, matches.size, up)
        scope.launch { listState.scrollToItem(rowOf[messages[matches[matchAt]].id] ?: 0) }
    }

    val online = chat.group || (preview && chat.id == "maya") || (secure && sendEnabled)
    val subtitle = when {
        chat.group && !preview -> groupSubtitle(groupMembers, sendEnabled)
        chat.group -> "Sample group · 6 members"
        preview && chat.id == "maya" -> "Internet"
        preview && chat.id == "updates" -> "Sample app updates"
        secure -> if (sendEnabled) "End-to-end encrypted" else status
        else -> "Sample conversation"
    }

    val sheetTopOffset by animateDpAsState(
        targetValue = if (stageExpanded && !selecting && !searching) 444.dp else 78.dp,
        animationSpec = if (yapMotionAllowed()) YapMotion.sheetSpring<androidx.compose.ui.unit.Dp>() else androidx.compose.animation.core.snap<androidx.compose.ui.unit.Dp>(),
        label = "conversationSheetTopOffset"
    )

    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        // Dark top stage. The compact bar or the expanded stage is the base; the selection bar and the search bar fade in over it.
        val barsMotion = yapMotionAllowed()
        val countShown = remember { mutableIntStateOf(0) }
        if (chosen.isNotEmpty()) countShown.intValue = chosen.size
        if (stageExpanded && !selecting && !searching) {
                // Solid Ink expanded stage behind the sheet
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(444.dp)
                        .background(YapSheetPalette.StageInk)
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 20.dp, vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally
                    ) {
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = back, modifier = Modifier.size(48.dp)) {
                                Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = YapSheetPalette.StageText)
                            }
                            Spacer(Modifier.weight(1f))
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                if (secure) {
                                    Icon(Icons.Outlined.Lock, null, tint = Lime, modifier = Modifier.size(13.dp))
                                }
                                Text(
                                    text = if (secure) "End-to-end encrypted" else "Sample preview",
                                    color = if (secure) Lime else YapSheetPalette.StageMuted,
                                    style = MaterialTheme.typography.labelMedium
                                )
                            }
                            Spacer(Modifier.weight(1f))
                            IconButton(onClick = { stageExpanded = false }, modifier = Modifier.size(48.dp)) {
                                Icon(Icons.Rounded.Close, "Collapse stage", tint = YapSheetPalette.StageText)
                            }
                        }

                        Box(
                            modifier = Modifier
                                .border(2.dp, if (online) Lime else YapSheetPalette.StageBorder, CircleShape)
                                .padding(3.dp)
                        ) {
                            YapAvatar(if (preview || secure) chat.name else "", chat.group, 54, photo = chat.photo)
                        }
                        Spacer(Modifier.height(6.dp))
                        Text(chat.name, color = YapSheetPalette.StageText, style = MaterialTheme.typography.titleMedium, fontSize = 17.sp)
                        Text(subtitle, color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Spacer(Modifier.height(12.dp))

                        Surface(
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(24.dp),
                            color = YapSheetPalette.StageCard
                        ) {
                            Column(
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(12.dp)
                            ) {
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                                    StageQuickButton(Icons.Rounded.Search, "Search", White) {
                                        stageExpanded = false
                                        searching = true
                                    }
                                    StageQuickButton(Icons.Outlined.Shield, "Verify", Lime) {
                                        stageExpanded = false
                                        controls()
                                    }
                                    StageQuickButton(Icons.Outlined.PermMedia, "Media", White) {
                                        stageExpanded = false
                                        if (chat.group) group() else controls()
                                    }
                                }
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                                    StageQuickButton(Icons.Outlined.Hub, "Mesh", Lime) {
                                        stageExpanded = false
                                        (openNetwork ?: controls)()
                                    }
                                    if (onToggleMute != null) {
                                        StageQuickButton(
                                            Icons.Outlined.NotificationsOff,
                                            if (muted) "Unmute" else "Mute",
                                            if (muted) Lime else White,
                                            onToggleMute
                                        )
                                    }
                                    StageQuickButton(
                                        Icons.Outlined.Person,
                                        if (chat.group) "Group" else "Contact",
                                        White
                                    ) {
                                        stageExpanded = false
                                        if (chat.group) group() else controls()
                                    }
                                }
                                Box(
                                    modifier = Modifier
                                        .size(46.dp)
                                        .clip(CircleShape)
                                        .background(Coral)
                                        .clickable { stageExpanded = false },
                                    contentAlignment = Alignment.Center
                                ) {
                                    Icon(Icons.Rounded.Close, "Collapse stage", tint = Ink, modifier = Modifier.size(20.dp))
                                }
                            }
                        }
                    }
                }
            } else {
                Row(
                    Modifier.fillMaxWidth().height(78.dp).padding(start = 6.dp, end = 6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    IconButton(onClick = back, modifier = Modifier.size(48.dp)) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = YapSheetPalette.StageText)
                    }
                    Box(Modifier.sharedAvatar(chat.id)) { YapAvatar(if (preview || secure) chat.name else "", chat.group, 40, photo = chat.photo) }
                    Spacer(Modifier.width(12.dp))
                    Column(
                        Modifier.weight(1f)
                            .clip(RoundedCornerShape(12.dp))
                            .clickable(onClickLabel = if (chat.group) "Group details" else "Expand chat actions") {
                                if (chat.group) group() else stageExpanded = true
                            }
                            .padding(vertical = 4.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp)
                    ) {
                        Text(
                            chat.name,
                            color = YapSheetPalette.StageText,
                            style = MaterialTheme.typography.titleMedium.copy(fontSize = 18.sp, fontWeight = FontWeight.Bold),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                            if (online) {
                                Box(Modifier.size(6.dp).background(Lime, CircleShape))
                            }
                            if (secure && sendEnabled) {
                                Icon(Icons.Outlined.Lock, null, tint = Lime, modifier = Modifier.size(12.dp))
                            }
                            Text(
                                buildString {
                                    append(subtitle)
                                    if (muted) append(" · Muted")
                                },
                                color = if (muted) YapSheetPalette.StageMuted else if (online) Lime else YapSheetPalette.StageMuted,
                                style = MaterialTheme.typography.labelMedium,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                        }
                    }
                    IconButton(onClick = { searching = true }, modifier = Modifier.size(48.dp)) {
                        Icon(Icons.Default.Search, "Search this chat", tint = YapSheetPalette.StageText)
                    }
                    IconButton(onClick = controls, modifier = Modifier.size(48.dp)) {
                        Icon(Icons.Default.MoreVert, if (secure) "Contact details" else "Connection controls", tint = YapSheetPalette.StageText)
                    }
                }
            }
        androidx.compose.animation.AnimatedVisibility(
            selecting,
            enter = YapMotion.enterOr(barsMotion) { YapMotion.itemIn() }, exit = YapMotion.exitOr(barsMotion) { YapMotion.itemOut() }
        ) {
            Box(Modifier.fillMaxWidth().background(YapSheetPalette.StageInk)) {
                Row(
                    Modifier.fillMaxWidth().height(78.dp).padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    IconButton(onClick = { chosen = emptySet() }) { Icon(Icons.Default.Close, "Cancel selection", tint = YapSheetPalette.StageText) }
                    Text("${countShown.intValue} selected", color = YapSheetPalette.StageText, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                    val single = messages.firstOrNull { it.id in chosen && !it.notice }.takeIf { chosen.size == 1 }
                    if (single != null && onReact != null && single.msgId != null && !preview) IconButton(onClick = {
                        onReplyChange(ReplyTarget(single.msgId, quoteOf(single.body), if (single.mine) "You" else single.sender ?: chat.name)); chosen = emptySet()
                    }) { Icon(Icons.AutoMirrored.Outlined.Reply, "Reply", tint = YapSheetPalette.StageText) }
                    if (single != null) IconButton(onClick = { details(single.id) }) { Icon(Icons.Outlined.Info, "Message details", tint = YapSheetPalette.StageText) }
                    val copyText = selectionCopyText(messages, chosen)
                    IconButton(onClick = {
                        clipboard.setText(AnnotatedString(copyText))
                        android.widget.Toast.makeText(context, "Copied", android.widget.Toast.LENGTH_SHORT).show()
                        chosen = emptySet()
                    }, enabled = copyText.isNotEmpty()) {
                        Icon(Icons.Outlined.ContentCopy, "Copy", tint = if (copyText.isNotEmpty()) YapSheetPalette.StageText else YapSheetPalette.StageMuted)
                    }
                    if (onForward != null && !preview) {
                        IconButton(onClick = {
                            onForward(messages.filter { it.id in chosen && !it.notice && it.msgId != null })
                            chosen = emptySet()
                        }) { Icon(Icons.AutoMirrored.Outlined.Send, "Forward", tint = YapSheetPalette.StageText) }
                    }
                    if (onDelete != null && !preview) {
                        IconButton(onClick = { confirmDelete = true }) { Icon(Icons.Outlined.Delete, "Delete for me", tint = YapSheetPalette.StageText) }
                    }
                }
            }
        }
        androidx.compose.animation.AnimatedVisibility(
            searching && !selecting,
            enter = YapMotion.enterOr(barsMotion) { YapMotion.itemIn() }, exit = YapMotion.exitOr(barsMotion) { YapMotion.itemOut() }
        ) {
            Box(Modifier.fillMaxWidth().background(YapSheetPalette.StageInk)) {
                Row(
                    Modifier.fillMaxWidth().height(78.dp).padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    IconButton(onClick = { searching = false; query = "" }) { Icon(Icons.Default.Close, "Close search", tint = YapSheetPalette.StageText) }
                    val focus = remember { FocusRequester() }
                    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
                    TextField(
                        query, { query = it }, singleLine = true,
                        placeholder = { Text("Search this chat", color = YapSheetPalette.StageMuted.copy(alpha = 0.7f)) },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { step(true) }),
                        colors = TextFieldDefaults.colors(
                            focusedTextColor = YapSheetPalette.StageText,
                            unfocusedTextColor = YapSheetPalette.StageText,
                            focusedContainerColor = Color.Transparent,
                            unfocusedContainerColor = Color.Transparent,
                            focusedIndicatorColor = Lime,
                            unfocusedIndicatorColor = YapSheetPalette.StageBorder,
                            cursorColor = Lime
                        ),
                        modifier = Modifier.weight(1f).focusRequester(focus)
                    )
                    Text(
                        if (query.isBlank()) "" else if (matches.isEmpty()) "None" else "${matchAt + 1}/${matches.size}",
                        color = YapSheetPalette.StageMuted,
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(horizontal = 6.dp).semantics { liveRegion = LiveRegionMode.Polite }
                    )
                    IconButton(onClick = { step(true) }, enabled = matches.isNotEmpty()) {
                        Icon(Icons.Default.KeyboardArrowUp, "Previous match", tint = if (matches.isNotEmpty()) YapSheetPalette.StageText else YapSheetPalette.StageMuted)
                    }
                    IconButton(onClick = { step(false) }, enabled = matches.isNotEmpty()) {
                        Icon(Icons.Default.KeyboardArrowDown, "Next match", tint = if (matches.isNotEmpty()) YapSheetPalette.StageText else YapSheetPalette.StageMuted)
                    }
                }
            }
        }


        // Foreground conversation sheet
        Surface(
            modifier = Modifier
                .fillMaxSize()
                .riseFromBottom()
                .padding(top = sheetTopOffset),
            shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
            color = YapSheetPalette.SheetWhite,
            shadowElevation = 10.dp
        ) {
            Column(Modifier.fillMaxSize()) {
                // Sheet pull handle to expand/collapse the dark stage
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .pointerInput(stageExpanded, selecting, searching) {
                            detectVerticalDragGestures { _, dragAmount ->
                                if (!selecting && !searching) {
                                    if (dragAmount > 18f && !stageExpanded) stageExpanded = true
                                    else if (dragAmount < -18f && stageExpanded) stageExpanded = false
                                }
                            }
                        }
                        .clickable(enabled = !selecting && !searching) { stageExpanded = !stageExpanded }
                        .padding(top = 12.dp, bottom = 6.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Box(
                        modifier = Modifier
                            .width(38.dp)
                            .height(4.dp)
                            .clip(RoundedCornerShape(50))
                            .background(YapSheetPalette.SheetHandle)
                    )
                }

                Box(Modifier.weight(1f).fillMaxWidth().onGloballyPositioned { listOrigin = it.positionInWindow() }) {
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(horizontal = 18.dp, vertical = 10.dp)
                    ) {
                        if (messages.isEmpty()) item {
                            Column(
                                Modifier.fillMaxWidth().padding(vertical = 48.dp, horizontal = 16.dp),
                                horizontalAlignment = Alignment.CenterHorizontally
                            ) {
                                Box(
                                    Modifier.size(56.dp).clip(CircleShape).background(YapSheetPalette.PillActiveBg),
                                    contentAlignment = Alignment.Center
                                ) {
                                    Icon(Icons.Outlined.Forum, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(28.dp))
                                }
                                Spacer(Modifier.height(14.dp))
                                Text("Say something.", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, color = YapSheetPalette.SheetInk)
                                Text(
                                    "Messages stay queued until a connection is available.",
                                    color = YapSheetPalette.SheetMuted,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.padding(top = 8.dp)
                                )
                            }
                        }
                        items(rows, key = { it.key }) { row ->
                            Column(yapAnimateItem(placement = false)) {
                            if (row is ConversationRow.Day) {
                                Row(
                                    Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 10.dp).semantics(mergeDescendants = true) { heading() },
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp)
                                ) {
                                    HorizontalDivider(Modifier.weight(1f), color = YapSheetPalette.SheetDivider)
                                    Text(
                                        row.label.uppercase(),
                                        color = YapSheetPalette.SheetMuted,
                                        style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 1.4.sp, fontWeight = FontWeight.SemiBold)
                                    )
                                    HorizontalDivider(Modifier.weight(1f), color = YapSheetPalette.SheetDivider)
                                }
                                return@items
                            }
                        }
                            val message = (row as ConversationRow.Message).message
                            val index = messageIndex.getValue(message.id)
                            val sameAsPrev = index > 0 && !messages[index - 1].notice && messages[index - 1].mine == message.mine && messages[index - 1].sender == message.sender && dayOf[index - 1] == dayOf[index]
                            val sameAsNext = index < messages.lastIndex && !messages[index + 1].notice && messages[index + 1].mine == message.mine && messages[index + 1].sender == message.sender && dayOf[index + 1] == dayOf[index]
                            if (index > 0 && dayOf[index - 1] == dayOf[index]) Spacer(Modifier.height(if (sameAsPrev) 4.dp else 12.dp))
                            if (message.notice) {
                                Box(Modifier.fillMaxWidth().padding(vertical = 4.dp), contentAlignment = Alignment.Center) {
                                    Text(message.body, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium, textAlign = TextAlign.Center)
                                }
                                return@items
                            }
                            MessageBubble(
                                message = message,
                                sameAsPrev = sameAsPrev,
                                sameAsNext = sameAsNext,
                                showMeta = !sameAsNext || message.failureReason != null || message.state.isNotEmpty(),
                                image = message.attachment?.let { images[it.id] },
                                openPhoto = { viewing = it },
                                selecting = selecting,
                                chosen = message.id in chosen,
                                toggle = { chosen = if (message.id in chosen) chosen - message.id else chosen + message.id },
                                query = query,
                                active = matches.getOrNull(matchAt) == index && query.isNotBlank(),
                                onAnchor = { r -> if (r != null) anchor = message.id to r else if (anchor?.first == message.id) anchor = null },
                                peerName = chat.name,
                                original = message.replyTo?.let { target -> messages.firstOrNull { it.msgId == target } },
                                openOriginal = {
                                    val at = messages.indexOfFirst { it.msgId == message.replyTo }
                                    if (at >= 0) scope.launch { followBottom = false; listState.scrollToItem(rowOf[messages[at].id] ?: 0) }
                                },
                                onReply = if (preview || message.msgId == null || onReact == null) null else ({
                                    onReplyChange(ReplyTarget(message.msgId, quoteOf(message.body), if (message.mine) "You" else message.sender ?: chat.name))
                                }),
                                onReact = if (preview || message.msgId == null) null else onReact?.let { r -> { emoji: String -> r(message, emoji) } },
                                onForward = if (preview || message.msgId == null) null else onForward?.let { f -> { f(listOf(message)) } }
                            )
                        }
                        if (!preview && (pending || messages.lastOrNull()?.failureReason != null || status.contains("permission", true))) item {
                            Text(
                                status,
                                style = MaterialTheme.typography.bodySmall,
                                color = YapSheetPalette.SheetMuted,
                                modifier = Modifier.padding(vertical = 12.dp).semantics { liveRegion = LiveRegionMode.Polite }
                            )
                        }
                    }

                    if (single != null && !preview && onReact != null && single.msgId != null) {
                        val mine = single.reactions.firstOrNull { it.who == "me" }?.emoji
                        val at = anchor?.takeIf { it.first == single.id }?.second
                        if (at != null) ReactionRow(mine, Modifier.anchoredTo(at.translate(-listOrigin.x, -listOrigin.y), single.mine), onPick = { emoji ->
                            onReact(single, if (emoji == mine) "" else emoji); chosen = emptySet()
                        }, more = { pickerOpen = true })
                    }
                    if (pickerOpen && single != null && onReact != null) EmojiPickerDialog(
                        dismiss = { pickerOpen = false },
                        pick = { emoji -> pickerOpen = false; onReact(single, emoji); chosen = emptySet() }
                    )
                    androidx.compose.animation.AnimatedVisibility(
                        awayFromBottom && !selecting, Modifier.align(Alignment.BottomEnd),
                        enter = YapMotion.enterOr(yapMotionAllowed()) { YapMotion.itemIn() }, exit = YapMotion.exitOr(yapMotionAllowed()) { YapMotion.itemOut() }
                    ) {
                        Box(Modifier.padding(end = 16.dp, bottom = 12.dp)) {
                            SmallFloatingActionButton(
                                onClick = { scope.launch { listState.scrollToItem(rows.size); followBottom = true; seen = messages.size } },
                                containerColor = YapSheetPalette.SheetSurface,
                                contentColor = YapSheetPalette.SheetInk,
                                shape = CircleShape,
                                modifier = Modifier.size(48.dp)
                            ) { Icon(Icons.Default.KeyboardArrowDown, if (fresh > 0) "Jump to latest, $fresh new" else "Jump to latest") }
                            if (fresh > 0) Box(
                                Modifier.align(Alignment.TopEnd).offset(x = 6.dp, y = (-6).dp).defaultMinSize(minWidth = 22.dp, minHeight = 22.dp)
                                    .background(Lime, CircleShape).padding(horizontal = 5.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(if (fresh > 99) "99+" else "$fresh", color = Ink, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold)
                            }
                        }
                    }
                }

                if (preview) {
                    Text(
                        "Preview only · Sending is disabled",
                        style = MaterialTheme.typography.labelMedium,
                        color = YapSheetPalette.SheetMuted,
                        modifier = Modifier.padding(horizontal = 22.dp, vertical = 4.dp)
                    )
                }
                if (secure && !sendEnabled) {
                    Text(status, color = YapSheetPalette.SheetMuted, modifier = Modifier.padding(horizontal = 22.dp, vertical = 6.dp))
                }
                if (!preview) AttachmentNotice()
                if (busyNote != null && !preview) Text(busyNote, color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.labelMedium,
                    modifier = Modifier.padding(horizontal = 22.dp, vertical = 4.dp).semantics { liveRegion = LiveRegionMode.Polite })
                var lastReply by remember { mutableStateOf(replyTo) }
                if (replyTo != null) lastReply = replyTo
                androidx.compose.animation.AnimatedVisibility(
                    replyTo != null && !preview,
                    enter = YapMotion.enterOr(barsMotion) { YapMotion.expandIn() }, exit = YapMotion.exitOr(barsMotion) { YapMotion.expandOut() }
                ) { lastReply?.let { ReplyBar(it) { onReplyChange(null) } } }
                Composer(
                    draft = if (preview) "" else draft,
                    onDraft = onDraft,
                    pending = pending,
                    enabled = !preview && sendEnabled,
                    send = send,
                    maxBytes = maxBytes,
                    onPhoto = if (preview) null else onPhoto,
                    onPicture = if (preview) null else onPicture,
                    onAttach = if (preview || attach == null) null else ({ attachOpen = true }),
                    onCamera = if (preview) null else attach?.camera,
                    focus = composerFocus
                )
            }
        }

        if (attachOpen && attach != null && !preview) AttachSheet(attach, onDismiss = { attachOpen = false })
        overlay()

        if (confirmDelete && onDelete != null) AlertDialog(
            onDismissRequest = { confirmDelete = false },
            containerColor = YapSheetPalette.SheetWhite,
            titleContentColor = YapSheetPalette.SheetInk,
            textContentColor = YapSheetPalette.SheetMuted,
            title = { Text(if (chosen.size == 1) "Delete this message?" else "Delete ${chosen.size} messages?") },
            text = { Text("They are removed from this phone only. Nobody else is told, and other phones keep their copies.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmDelete = false
                    messages.filter { it.id in chosen && !it.notice }.forEach(onDelete)
                    chosen = emptySet()
                }) { Text("Delete", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold) }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
            }
        )
    }
}

@Composable
internal fun StageQuickButton(
    icon: ImageVector,
    label: String,
    tint: Color,
    onClick: () -> Unit
) {
    Column(
        modifier = Modifier
            .widthIn(min = 74.dp)
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClick = onClick)
            .padding(vertical = 8.dp, horizontal = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        Box(
            modifier = Modifier
                .size(48.dp)
                .clip(CircleShape)
                .background(YapSheetPalette.StageInk)
                .border(1.dp, YapSheetPalette.StageBorder, CircleShape),
            contentAlignment = Alignment.Center
        ) {
            Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(21.dp))
        }
        Text(
            text = label,
            color = YapSheetPalette.StageMuted,
            style = MaterialTheme.typography.labelMedium
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MessageBubble(
    message: ChatMessage,
    sameAsPrev: Boolean,
    sameAsNext: Boolean,
    showMeta: Boolean,
    image: ImageBitmap? = null,
    openPhoto: (ImageBitmap) -> Unit = {},
    selecting: Boolean = false,
    chosen: Boolean = false,
    toggle: () -> Unit = {},
    query: String = "",
    active: Boolean = false,
    onAnchor: (androidx.compose.ui.geometry.Rect?) -> Unit = {},
    peerName: String = "",
    original: ChatMessage? = null,
    openOriginal: () -> Unit = {},
    onReply: (() -> Unit)? = null,
    onReact: ((String) -> Unit)? = null,
    onForward: (() -> Unit)? = null
) {
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    val limit = with(density) { SwipeTrigger.toPx() }
    val reach = with(density) { SwipeReach.toPx() }
    val shift = remember { androidx.compose.animation.core.Animatable(0f) }
    val swipeScope = rememberCoroutineScope()
    val motion = yapMotionAllowed()
    val canSwipe = !selecting && (onReply != null || onForward != null)
    val place = remember { arrayOfNulls<androidx.compose.ui.layout.LayoutCoordinates>(1) }
    LaunchedEffect(chosen) { if (chosen) place[0]?.takeIf { it.isAttached }?.let { onAnchor(it.boundsInWindow()) } }
    DisposableEffect(chosen) { onDispose { if (chosen) onAnchor(null) } }
    val actions = buildList {
        if (onReply != null) add(CustomAccessibilityAction("Reply") { onReply(); true })
        if (onForward != null) add(CustomAccessibilityAction("Forward") { onForward(); true })
    }

    Box(
        Modifier.fillMaxWidth().then(if (!canSwipe) Modifier else Modifier.pointerInput(onReply, onForward) {
            var passed = false
            detectHorizontalDragGestures(
                onDragStart = { passed = false },
                onDragEnd = {
                    val at = shift.value
                    if (at >= limit && onReply != null) onReply() else if (at <= -limit && onForward != null) onForward()
                    swipeScope.launch { if (motion) shift.animateTo(0f, YapMotion.sheetSpring()) else shift.snapTo(0f) }
                },
                onDragCancel = { swipeScope.launch { if (motion) shift.animateTo(0f, YapMotion.sheetSpring()) else shift.snapTo(0f) } },
                onHorizontalDrag = { change, amount ->
                    change.consume()
                    val next = (shift.value + amount * 0.6f).coerceIn(if (onForward != null) -reach else 0f, if (onReply != null) reach else 0f)
                    swipeScope.launch { shift.snapTo(next) }
                    val now = kotlin.math.abs(next) >= limit
                    if (now && !passed) haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.TextHandleMove)
                    passed = now
                }
            )
        })
    ) {
        val progress = (kotlin.math.abs(shift.value) / limit).coerceIn(0f, 1f)
        if (shift.value > 0f) Icon(
            Icons.AutoMirrored.Outlined.Reply, null,
            tint = if (progress >= 1f) Lime else YapSheetPalette.SheetMuted,
            modifier = Modifier.align(Alignment.CenterStart).padding(start = 16.dp).size(24.dp).graphicsLayer { alpha = progress; scaleX = 0.6f + 0.4f * progress; scaleY = 0.6f + 0.4f * progress }
        )
        if (shift.value < 0f) Icon(
            Icons.AutoMirrored.Outlined.Send, null,
            tint = if (progress >= 1f) Lime else YapSheetPalette.SheetMuted,
            modifier = Modifier.align(Alignment.CenterEnd).padding(end = 16.dp).size(24.dp).graphicsLayer { alpha = progress; scaleX = 0.6f + 0.4f * progress; scaleY = 0.6f + 0.4f * progress }
        )
    Column(
        Modifier.fillMaxWidth()
            .offset { androidx.compose.ui.unit.IntOffset(shift.value.toInt(), 0) }
            .background(if (chosen) YapSheetPalette.PillActiveBg else Color.Transparent)
            .semantics { selected = chosen; if (actions.isNotEmpty()) customActions = actions },
        horizontalAlignment = if (message.mine) Alignment.End else Alignment.Start
    ) {
        if (message.sender != null && !sameAsPrev) {
            Text(
                message.sender,
                color = if (YapSheetPalette.IsDark) Lime else YapSheetPalette.PillActiveText,
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(start = 6.dp, bottom = 2.dp)
            )
        }
        // Voice notes take the normal bubble (lime when yours), so the bars and times stay easy to read; other files get the blue file bubble.
        val sticker = message.attachment?.isSticker == true
        // A GIF sits in a normal bubble and a sticker in none, so neither gets the blue file card.
        val file = message.fileName != null && message.attachment?.kind != 2 && !sticker && message.attachment?.isGif != true
        val photo = message.attachment?.takeIf { it.kind == 1 }
        val bubble = RoundedCornerShape(
            topStart = if (!message.mine && sameAsPrev) 8.dp else 20.dp,
            topEnd = if (message.mine && sameAsPrev) 8.dp else 20.dp,
            bottomStart = if (!message.mine) (if (sameAsNext) 8.dp else 6.dp) else 20.dp,
            bottomEnd = if (message.mine) (if (sameAsNext) 8.dp else 6.dp) else 20.dp
        )
        val modifier = if (sticker) {
            Modifier
        } else if (file) {
            Modifier.clip(bubble)
                .background(YapSheetPalette.CobaltSoft, bubble)
                .border(1.dp, YapSheetPalette.FileBorder, bubble)
        } else if (message.mine) {
            Modifier.clip(bubble)
                .background(LimeBrush, bubble)
                .border(1.dp, YapSheetPalette.OutgoingBorder, bubble)
        } else {
            Modifier.clip(bubble)
                .background(YapSheetPalette.SheetSurface, bubble)
                .border(1.dp, YapSheetPalette.SheetBorder, bubble)
        }
        Row(
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            if (message.mine) {
                Box(Modifier.padding(bottom = 2.dp)) {
                    DeliveryGlyph(
                        delivered = message.recipientReceiptAt != null,
                        sent = message.acknowledgedAt != null,
                        failed = message.failureReason != null
                    )
                }
            }
            Box {
                Column(
                    Modifier.widthIn(max = if (message.mine) 268.dp else 286.dp)
                        .onGloballyPositioned { place[0] = it; if (chosen) onAnchor(it.boundsInWindow()) }
                        .then(Modifier.semantics { this.testTag = if (sticker) "no-bubble" else "bubble" })
                        .then(modifier)
                        .combinedClickable(
                            onClickLabel = if (photo != null && image != null) "Open photo" else null,
                            onLongClickLabel = "Select message",
                            onLongClick = toggle,
                            onClick = { if (selecting) toggle() else if (photo != null && image != null) openPhoto(image) }
                        )
                        .padding(horizontal = if (sticker) 0.dp else 15.dp, vertical = if (sticker) 0.dp else 10.dp)
                ) {
                    if (message.forwarded) Text(
                        "Forwarded", color = if (message.mine) Ink.copy(alpha = 0.7f) else YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.labelSmall.copy(fontStyle = androidx.compose.ui.text.font.FontStyle.Italic),
                        modifier = Modifier.padding(bottom = 4.dp)
                    )
                    if (message.replyTo != null || message.replyQuote != null) QuoteBlock(message, original, peerName, { if (selecting) toggle() else openOriginal() }, toggle)
                    if (photo != null) {
                        val frame = RoundedCornerShape(14.dp)
                        if (image != null) {
                            androidx.compose.foundation.Image(
                                image, "Photo",
                                Modifier.widthIn(max = 240.dp).heightIn(max = 300.dp).clip(frame),
                                contentScale = ContentScale.Fit
                            )
                        } else {
                            Box(
                                Modifier.size(width = 200.dp, height = 140.dp).clip(frame).background(YapSheetPalette.SheetSurface),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    when {
                                        photo.ready -> "Opening photo…"
                                        photo.noSpace -> "Not saved · attachment storage is full"
                                        photo.state == 0 -> "Photo not available"
                                        else -> "Receiving photo · ${if (photo.encryptedSize > 0) photo.received * 100 / photo.encryptedSize else 0}%"
                                    },
                                    color = if (message.mine) Ink else YapSheetPalette.SheetMuted,
                                    style = MaterialTheme.typography.labelMedium
                                )
                            }
                        }
                    } else if (message.attachment?.isGif == true || sticker) {
                        GifContent(message.attachment, message.mine, selecting)
                    } else if (message.attachment != null) {
                        AttachmentBubbleContent(message.attachment, message.mine, message.sender)
                    } else if (file) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Box(
                                Modifier.size(40.dp).background(Blue, RoundedCornerShape(12.dp)),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(Icons.Outlined.Description, null, tint = White, modifier = Modifier.size(22.dp))
                            }
                            Spacer(Modifier.width(12.dp))
                            Column {
                                Text(message.fileName.orEmpty(), color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                                Text(message.fileSize.orEmpty(), color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
                            }
                        }
                    } else {
                        Text(
                            messageText(
                                message.body,
                                if (message.mine) Ink else YapSheetPalette.SheetCobalt,
                                query,
                                active,
                                Coral.copy(alpha = 0.35f),
                                Coral
                            ),
                            color = if (message.mine) YapSheetPalette.OutgoingText else YapSheetPalette.SheetInk,
                            style = MaterialTheme.typography.bodyLarge.copy(
                                fontWeight = if (message.mine) FontWeight.Medium else FontWeight.Normal
                            )
                        )
                    }
                }
            }
        }
        if (message.reactions.isNotEmpty()) Row(Modifier.padding(top = 4.dp, start = 6.dp, end = 6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            reactionChips(message.reactions).forEach { (emoji, count, mine) ->
                val label = (if (count > 1) "$count people reacted" else if (mine) "You reacted" else "Reacted") + " $emoji" + if (onReact != null) ", tap to " + (if (mine) "remove" else "add yours") else ""
                Row(
                    Modifier.heightIn(min = 28.dp).clip(RoundedCornerShape(14.dp))
                        .background(if (mine) YapSheetPalette.PillActiveBg else YapSheetPalette.SheetSurface)
                        .border(1.dp, if (mine) Lime else YapSheetPalette.SheetBorder, RoundedCornerShape(14.dp))
                        .then(if (onReact != null) Modifier.clickable(role = Role.Button, onClickLabel = if (mine) "Remove your reaction" else "React the same") { onReact(if (mine) "" else emoji) } else Modifier)
                        .padding(horizontal = 8.dp, vertical = 2.dp)
                        .semantics(mergeDescendants = true) { contentDescription = label },
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(emoji, fontSize = 14.sp)
                    if (count > 1) Text(" $count", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelMedium)
                }
            }
        }
        val showStateText = message.failureReason != null || (
            message.state.isNotEmpty() &&
                !message.state.equals("Delivered", ignoreCase = true) &&
                !message.state.equals("Relayed", ignoreCase = true)
            )
        if (showMeta && (message.createdAt > 0 || showStateText)) {
            Row(
                modifier = Modifier.padding(top = 4.dp, start = 4.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                if (showStateText) {
                    Text(
                        message.state,
                        color = if (message.failureReason != null) YapSheetPalette.SheetDanger else YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.labelSmall
                    )
                }
                if (message.createdAt > 0) {
                    Text(
                        messageTime(if (file) message.recipientReceiptAt ?: message.acknowledgedAt ?: message.createdAt else message.createdAt),
                        color = YapSheetPalette.SheetMuted,
                        style = MaterialTheme.typography.labelSmall.copy(fontSize = 11.sp)
                    )
                }
            }
        }
    }
    }
}

/** The quoted message inside a reply bubble. Tapping it scrolls to the original when this phone has it. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun QuoteBlock(message: ChatMessage, original: ChatMessage?, peerName: String, open: () -> Unit, longPress: () -> Unit) {
    val text = original?.body?.let(::quoteOf) ?: message.replyQuote.orEmpty()
    val author = when {
        original == null -> "Earlier message"
        original.mine -> "You"
        else -> original.sender ?: peerName
    }
    val ink = if (message.mine) Ink else YapSheetPalette.SheetInk
    Row(
        Modifier.padding(bottom = 6.dp).fillMaxWidth().heightIn(min = 36.dp)
            .clip(RoundedCornerShape(10.dp)).background(ink.copy(alpha = 0.08f))
            .combinedClickable(role = Role.Button, onClickLabel = if (original != null) "Go to the original message" else null, onLongClickLabel = "Select message", onLongClick = longPress, onClick = { if (original != null) open() })
            .semantics(mergeDescendants = true) { contentDescription = "Replying to $author: $text" },
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(Modifier.width(4.dp).heightIn(min = 36.dp).background(if (message.mine) Ink else Lime))
        Column(Modifier.padding(horizontal = 10.dp, vertical = 6.dp)) {
            Text(author, color = ink, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(text.ifEmpty { "Message" }, color = ink.copy(alpha = 0.8f), style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** "Replying to …" above the composer, with a way to cancel. */
@Composable
private fun ReplyBar(reply: ReplyTarget, cancel: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(top = 6.dp).clip(RoundedCornerShape(14.dp))
            .background(YapSheetPalette.SheetSurface).border(1.dp, YapSheetPalette.SheetBorder, RoundedCornerShape(14.dp)),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Box(Modifier.width(4.dp).height(44.dp).background(Lime))
        Column(Modifier.weight(1f).padding(horizontal = 10.dp, vertical = 6.dp)) {
            Text("Replying to ${reply.author}", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(reply.quote.ifEmpty { "Message" }, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = cancel, modifier = Modifier.size(48.dp)) { Icon(Icons.Default.Close, "Cancel reply", tint = YapSheetPalette.SheetMuted) }
    }
}

@Composable
private fun DeliveryGlyph(delivered: Boolean, sent: Boolean, failed: Boolean) {
    if (failed) {
        Icon(Icons.Outlined.ErrorOutline, "Send not confirmed", tint = YapSheetPalette.SheetDanger, modifier = Modifier.size(16.dp))
        return
    }
    val label = when {
        delivered -> "Delivered"
        sent -> "Sent"
        else -> "Waiting to send"
    }
    val sentBg = YapSheetPalette.PillActiveBg
    val sentStroke = YapSheetPalette.PillActiveText
    val waitBg = YapSheetPalette.SheetSurface
    val waitStroke = YapSheetPalette.SheetMuted
    Canvas(
        Modifier.size(18.dp)
            .semantics { contentDescription = label }
    ) {
        val s = size.minDimension
        val radius = s / 2f
        val center = Offset(radius, radius)
        val stroke = 1.7.dp.toPx()
        val style = Stroke(width = stroke, cap = StrokeCap.Round, join = StrokeJoin.Round)
        when {
            delivered -> {
                drawCircle(Lime, radius = radius, center = center)
                val firstCheck = Path().apply {
                    moveTo(0.17f * s, 0.53f * s)
                    lineTo(0.28f * s, 0.65f * s)
                    lineTo(0.48f * s, 0.36f * s)
                }
                val secondCheck = Path().apply {
                    moveTo(0.50f * s, 0.55f * s)
                    lineTo(0.59f * s, 0.65f * s)
                    lineTo(0.79f * s, 0.36f * s)
                }
                drawPath(firstCheck, Ink, style = style)
                drawPath(secondCheck, Ink, style = style)
            }
            sent -> {
                drawCircle(sentBg, radius = radius, center = center)
                drawCircle(sentStroke.copy(alpha = 0.6f), radius = radius - 0.5.dp.toPx(), center = center, style = Stroke(1.dp.toPx()))
                val check = Path().apply {
                    moveTo(0.29f * s, 0.52f * s)
                    lineTo(0.43f * s, 0.66f * s)
                    lineTo(0.72f * s, 0.35f * s)
                }
                drawPath(check, sentStroke, style = style)
            }
            else -> {
                drawCircle(waitBg, radius = radius, center = center)
                drawCircle(waitStroke.copy(alpha = 0.5f), radius = radius - 0.5.dp.toPx(), center = center, style = Stroke(1.dp.toPx()))
                drawLine(waitStroke, center, Offset(center.x, center.y - radius * 0.45f), strokeWidth = 1.4.dp.toPx(), cap = StrokeCap.Round)
                drawLine(waitStroke, center, Offset(center.x + radius * 0.38f, center.y + radius * 0.12f), strokeWidth = 1.4.dp.toPx(), cap = StrokeCap.Round)
            }
        }
    }
}

@Composable
private fun Composer(
    draft: String,
    onDraft: (String) -> Unit,
    pending: Boolean,
    enabled: Boolean,
    send: () -> Unit,
    maxBytes: Int,
    onPhoto: (() -> Unit)? = null,
    onPicture: ((android.net.Uri, List<String>) -> Unit)? = null,
    onAttach: (() -> Unit)? = null,
    onCamera: (() -> Unit)? = null,
    focus: FocusRequester = remember { FocusRequester() }
) {
    val bytes = draft.toByteArray(Charsets.UTF_8).size
    val canSend = enabled && bytes in 1..maxBytes && !pending
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(24.dp)
    val voice = rememberVoiceState()
    val actions = LocalAttachmentActions.current
    // The field keeps its own text state so that it can take GIFs and stickers from the keyboard (only this kind of field tells the
    // keyboard that it does). The draft the screen holds and the field's text follow each other.
    val field = androidx.compose.foundation.text.input.rememberTextFieldState(draft)
    val currentDraft by rememberUpdatedState(draft)
    val currentOnDraft by rememberUpdatedState(onDraft)
    LaunchedEffect(field) { snapshotFlow { field.text.toString() }.collect { if (it != currentDraft) currentOnDraft(it) } }
    LaunchedEffect(draft) { if (field.text.toString() != draft) field.edit { replace(0, length, draft) } }
    val borderColour = when {
        bytes > maxBytes -> YapSheetPalette.SheetDanger
        focused -> if (YapSheetPalette.IsDark) Lime.copy(alpha = 0.6f) else YapSheetPalette.PillActiveText.copy(alpha = 0.45f)
        else -> Color.Transparent
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp)) {
        VoiceStrip(voice, enabled && !pending)
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clip(shape)
                    .background(YapSheetPalette.SheetSurface, shape)
                    .border(1.dp, borderColour, shape)
                    .padding(horizontal = 4.dp)
            ) {
                Row(verticalAlignment = Alignment.Bottom) {
                androidx.compose.foundation.text.BasicTextField(
                    state = field,
                    enabled = enabled,
                    lineLimits = androidx.compose.foundation.text.input.TextFieldLineLimits.MultiLine(minHeightInLines = 1, maxHeightInLines = 4),
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = if (enabled) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    onKeyboardAction = { if (canSend) send() },
                    cursorBrush = androidx.compose.ui.graphics.SolidColor(YapSheetPalette.PillActiveText),
                    decorator = { inner ->
                        Box(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 14.dp, bottom = 14.dp)) {
                            if (field.text.isEmpty()) Text("Message…", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyLarge)
                            inner()
                        }
                    },
                    modifier = Modifier.weight(1f).focusRequester(focus).onFocusChanged { focused = it.isFocused }
                        .then(if (onPicture != null && enabled && !pending) Modifier.keyboardPictures(onPicture) else Modifier)
                )
                // The paperclip and the camera sit inside the end of the field. The camera goes while there is text and comes back when it is empty.
                val tools = enabled && !pending && !voice.recording
                if (onAttach != null) IconButton(onClick = onAttach, enabled = tools, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Outlined.AttachFile, "Attach", tint = if (tools) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted)
                }
                if (onCamera != null && draft.isEmpty()) IconButton(onClick = onCamera, enabled = tools, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Outlined.CameraAlt, "Take a photo", tint = if (tools) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted)
                }
                }
            }
            if (bytes == 0 && actions != null) VoiceHoldButton(voice, enabled && !pending)
            else FilledIconButton(
                onClick = send,
                enabled = canSend,
                modifier = Modifier.size(48.dp),
                shape = CircleShape,
                colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = Lime,
                    contentColor = Ink,
                    disabledContainerColor = YapSheetPalette.SheetSurface,
                    disabledContentColor = YapSheetPalette.SheetMuted
                )
            ) {
                Icon(Icons.Default.ArrowUpward, "Send", modifier = Modifier.size(22.dp))
            }
        }
        if (enabled && (pending || bytes >= maxBytes * 7 / 10)) {
            Text(
                when {
                    pending -> "Saving to queue…"
                    bytes > maxBytes -> "$bytes / $maxBytes UTF-8 bytes · Shorten your message"
                    else -> "$bytes / $maxBytes UTF-8 bytes"
                },
                color = if (bytes > maxBytes) YapSheetPalette.SheetDanger else YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(start = 10.dp, top = 6.dp)
            )
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Preview(showBackground = true, backgroundColor = 0xFF06080E, uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
fun ConversationScreenPreview() {
    val now = 1_760_000_000_000L
    YapTheme {
        ConversationScreen(
            chat = ChatSummary("secure:ravi", "Ravi", "Paired · Nearby ready"),
            messages = listOf(
                ChatMessage(false, "Are you still around Anfield?", id = 1L, createdAt = now - 480_000L, secure = true),
                ChatMessage(
                    true, "Yeah, just left the shop.", id = 2L, createdAt = now - 360_000L,
                    acknowledgedAt = now - 350_000L, recipientReceiptAt = now - 340_000L, secure = true
                ),
                ChatMessage(false, "Nice. Can you send the notes?", id = 3L, createdAt = now - 240_000L, secure = true),
                ChatMessage(
                    true, "meeting_notes.pdf", "", id = 4L, createdAt = now - 180_000L,
                    acknowledgedAt = now - 170_000L, recipientReceiptAt = now - 120_000L, secure = true,
                    fileName = "meeting_notes.pdf", fileSize = "184 KB"
                ),
                ChatMessage(
                    true, "Meeting at the café?", id = 5L, createdAt = now - 60_000L,
                    acknowledgedAt = now - 45_000L, secure = true
                )
            ),
            preview = false,
            draft = "See you soon!",
            onDraft = {},
            pending = false,
            status = "Paired · Nearby ready",
            send = {},
            back = {},
            controls = {},
            group = {},
            details = {},
            maxBytes = 4096,
            sendEnabled = true,
            secure = true
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ConversationGroupScreenPreview() {
    val now = 1_760_000_000_000L
    YapTheme {
        ConversationScreen(
            chat = ChatSummary("group:anfield", "Anfield Crew", "", group = true),
            messages = listOf(
                ChatMessage(false, "Priya changed the group name to \u201CAnfield Crew\u201D", id = -1L, createdAt = now - 600_000L, notice = true, group = true),
                ChatMessage(false, "Meet outside the main gate at 6?", id = 11L, createdAt = now - 300_000L, sender = "Priya", group = true),
                ChatMessage(true, "Sounds good, bringing the banner.", id = 12L, createdAt = now - 180_000L, acknowledgedAt = now - 160_000L, group = true),
                ChatMessage(false, "On my way now.", id = 13L, createdAt = now - 60_000L, sender = "Ravi", group = true)
            ),
            preview = false,
            draft = "",
            onDraft = {},
            pending = false,
            status = "",
            send = {},
            back = {},
            controls = {},
            group = {},
            details = {},
            maxBytes = 4096,
            sendEnabled = true,
            secure = true,
            groupMembers = 5
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ConversationEmptyScreenPreview() {
    YapTheme {
        ConversationScreen(
            chat = ChatSummary("secure:sam", "Sam", "Paired · Nearby ready"),
            messages = emptyList(),
            preview = false,
            draft = "",
            onDraft = {},
            pending = false,
            status = "Paired · Nearby ready",
            send = {},
            back = {},
            controls = {},
            group = {},
            details = {},
            maxBytes = 4096,
            sendEnabled = true,
            secure = true
        )
    }
}

/** The text "Copy" puts on the clipboard: the message text, or nothing for a photo or file without a caption. */
internal fun messageCopyText(message: ChatMessage): String? {
    if (message.fileName != null) return null
    val photo = message.attachment?.takeIf { it.kind == 1 }
    val text = message.body.trim()
    if (text.isEmpty() || (photo != null && (text == photo.name || text.equals("Photo", ignoreCase = true)))) return null
    return message.body
}

/** One row of the long-press menu: a lime/green icon in a soft circle, then the label. */

/** How far a message must be dragged before the swipe counts, and how far it can go. */
private val SwipeTrigger = 64.dp
private val SwipeReach = 96.dp

/** The quick reactions, shown above a selected message, with a "+" for any other emoji. */
@Composable
private fun ReactionRow(mine: String?, modifier: Modifier, onPick: (String) -> Unit, more: () -> Unit) {
    Surface(modifier, shape = RoundedCornerShape(28.dp), color = YapSheetPalette.SheetWhite, shadowElevation = 10.dp, border = androidx.compose.foundation.BorderStroke(1.dp, YapSheetPalette.SheetBorder)) {
        Row(Modifier.padding(horizontal = 6.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            QuickReactions.forEach { emoji ->
                Box(
                    Modifier.size(48.dp).clip(CircleShape).background(if (emoji == mine) YapSheetPalette.PillActiveBg else Color.Transparent)
                        .clickable(role = Role.Button) { onPick(emoji) }
                        .semantics { contentDescription = if (emoji == mine) "Remove reaction $emoji" else "React $emoji" },
                    contentAlignment = Alignment.Center
                ) { Text(emoji, fontSize = 24.sp) }
            }
            Box(
                Modifier.size(48.dp).clip(CircleShape).background(YapSheetPalette.SheetSurface)
                    .clickable(role = Role.Button, onClick = more).semantics { contentDescription = "More emoji" },
                contentAlignment = Alignment.Center
            ) { Icon(Icons.Default.Add, null, tint = YapSheetPalette.SheetInk) }
        }
    }
}

/**
 * Puts the emoji row next to the message it belongs to: just above it, or just below when there is no room above, lined up with
 * the bubble's side (right for your own messages, left for theirs), and always inside the area it is placed in.
 */
private fun Modifier.anchoredTo(bubble: androidx.compose.ui.geometry.Rect, mine: Boolean): Modifier = layout { measurable, constraints ->
    val gap = 8.dp.roundToPx()
    val placeable = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
    val width = constraints.maxWidth
    val height = constraints.maxHeight
    layout(width, height) {
        val above = bubble.top - placeable.height - gap
        val y = (if (above >= 0f) above else bubble.bottom + gap).toInt().coerceIn(0, (height - placeable.height).coerceAtLeast(0))
        val x = (if (mine) bubble.right - placeable.width else bubble.left).toInt().coerceIn(0, (width - placeable.width).coerceAtLeast(0))
        placeable.placeRelative(x, y)
    }
}
