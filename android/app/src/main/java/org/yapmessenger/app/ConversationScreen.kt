package org.yapmessenger.app

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.CheckCircleOutline
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.AttachFile
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Forum
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Info
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** The line under a real group's name: its member count from the log, and whether this phone can send. */
internal fun groupSubtitle(members: Int?, canSend: Boolean): String {
    val count = members?.let { "$it member" + if (it == 1) "" else "s" }
    return listOfNotNull(count, if (canSend) "End-to-end encrypted" else "You are not a member").joinToString(" · ")
}

@Composable
internal fun ConversationScreen(chat: ChatSummary, messages: List<ChatMessage>, preview: Boolean,
    draft: String, onDraft: (String) -> Unit, pending: Boolean, status: String, send: () -> Unit,
    back: () -> Unit, controls: () -> Unit, group: () -> Unit, details: (Long) -> Unit,
    maxBytes: Int = 4096, sendEnabled: Boolean = true, secure: Boolean = false,
    images: Map<String, ImageBitmap> = emptyMap(), onPhoto: (() -> Unit)? = null, groupMembers: Int? = null,
    onDelete: ((ChatMessage) -> Unit)? = null) {
    val listState = rememberLazyListState()
    var viewing by remember { mutableStateOf<ImageBitmap?>(null) }
    viewing?.let { PhotoViewer(it) { viewing = null } }
    val scope = rememberCoroutineScope()
    var chosen by remember { mutableStateOf(setOf<Long>()) }
    var confirmDelete by remember { mutableStateOf(false) }
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var matchAt by remember { mutableIntStateOf(0) }
    val matches = remember(messages, query) { searchMatches(messages, query) }
    val selecting = chosen.isNotEmpty()
    val context = androidx.compose.ui.platform.LocalContext.current
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    androidx.activity.compose.BackHandler(enabled = selecting || searching) { if (selecting) chosen = emptySet() else { searching = false; query = "" } }
    // Stay at the bottom only while the reader is there: a message arriving while they read older ones must not move the list.
    var followBottom by remember { mutableStateOf(true) }
    LaunchedEffect(listState) { snapshotFlow { listState.isScrollInProgress }.drop(1).collect { if (!it) followBottom = !listState.canScrollForward } }
    var seen by remember { mutableIntStateOf(messages.size) }
    LaunchedEffect(messages.size, pending) {
        if (messages.isNotEmpty() && (followBottom || messages.last().mine)) { listState.scrollToItem(messages.size); followBottom = true }
    }
    LaunchedEffect(messages.size, followBottom) { if (followBottom) seen = messages.size }
    val fresh = newSince(messages, seen)
    val awayFromBottom by remember { derivedStateOf { listState.canScrollForward } }
    LaunchedEffect(matches) { matchAt = matches.lastIndex.coerceAtLeast(0); matches.getOrNull(matchAt)?.let { listState.scrollToItem(it + 1) } }
    fun step(up: Boolean) {
        if (matches.isEmpty()) return
        matchAt = stepMatch(matchAt, matches.size, up)
        scope.launch { listState.scrollToItem(matches[matchAt] + 1) }
    }
    val online = chat.group || (preview && chat.id == "maya") || (secure && sendEnabled)
    val subtitle = when {
        // A real group shows its real member count; the sample text is the design preview's only.
        chat.group && !preview -> groupSubtitle(groupMembers, sendEnabled)
        chat.group -> "Sample group · 6 members"
        preview && chat.id == "maya" -> "Internet"
        preview && chat.id == "updates" -> "Sample app updates"
        secure -> if (sendEnabled) "End-to-end encrypted" else status
        else -> "Sample conversation"
    }
    Box(Modifier.fillMaxSize().background(Ink)) {
        // Subtle editorial dot grid across the chat canvas
        Canvas(Modifier.fillMaxSize()) {
            val step = 28.dp.toPx()
            val dotRadius = 0.9.dp.toPx()
            val dotColor = Color.White.copy(alpha = 0.035f)
            var y = step / 2
            while (y < size.height) {
                var x = step / 2
                while (x < size.width) {
                    drawCircle(dotColor, dotRadius, Offset(x, y))
                    x += step
                }
                y += step
            }
        }
        Column(Modifier.fillMaxSize()) {
            Column(Modifier.fillMaxWidth().background(Color(0xFF0A0D15))) {
                if (selecting) Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { chosen = emptySet() }) { Icon(Icons.Default.Close, "Cancel selection", tint = White) }
                    Text("${chosen.size} selected", color = White, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
                    val copyText = selectionCopyText(messages, chosen)
                    IconButton(onClick = {
                        clipboard.setText(androidx.compose.ui.text.AnnotatedString(copyText))
                        android.widget.Toast.makeText(context, "Copied", android.widget.Toast.LENGTH_SHORT).show()
                        chosen = emptySet()
                    }, enabled = copyText.isNotEmpty()) { Icon(Icons.Outlined.ContentCopy, "Copy", tint = if (copyText.isNotEmpty()) White else Soft) }
                    if (onDelete != null && !preview) IconButton(onClick = { confirmDelete = true }) { Icon(Icons.Outlined.Delete, "Delete for me", tint = White) }
                } else if (searching) Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { searching = false; query = "" }) { Icon(Icons.Default.Close, "Close search", tint = White) }
                    val focus = remember { androidx.compose.ui.focus.FocusRequester() }
                    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
                    TextField(
                        query, { query = it }, singleLine = true,
                        placeholder = { Text("Search this chat", color = Soft.copy(alpha = 0.7f)) },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { step(true) }),
                        colors = TextFieldDefaults.colors(focusedTextColor = White, unfocusedTextColor = White, focusedContainerColor = Color.Transparent,
                            unfocusedContainerColor = Color.Transparent, focusedIndicatorColor = Lime, unfocusedIndicatorColor = Surface2, cursorColor = Lime),
                        modifier = Modifier.weight(1f).focusRequester(focus)
                    )
                    Text(if (query.isBlank()) "" else if (matches.isEmpty()) "None" else "${matchAt + 1}/${matches.size}", color = Soft, style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(horizontal = 6.dp).semantics { liveRegion = LiveRegionMode.Polite })
                    IconButton(onClick = { step(true) }, enabled = matches.isNotEmpty()) { Icon(Icons.Default.KeyboardArrowUp, "Previous match", tint = if (matches.isNotEmpty()) White else Soft) }
                    IconButton(onClick = { step(false) }, enabled = matches.isNotEmpty()) { Icon(Icons.Default.KeyboardArrowDown, "Next match", tint = if (matches.isNotEmpty()) White else Soft) }
                } else Row(
                    Modifier.fillMaxWidth().padding(start = 8.dp, end = 10.dp, top = 12.dp, bottom = 10.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    IconButton(onClick = back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back", tint = White) }
                    YapAvatar(if (preview || secure) chat.name else "", chat.group, 42, photo = chat.photo)
                    Spacer(Modifier.width(12.dp))
                    Column(
                        Modifier.weight(1f).then(if (chat.group) Modifier.clickable(onClickLabel = "Group details", onClick = group) else Modifier),
                        verticalArrangement = Arrangement.spacedBy(2.dp)
                    ) {
                        Text(
                            chat.name,
                            color = White,
                            style = MaterialTheme.typography.titleLarge.copy(fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp)
                        )
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            if (online) {
                                Box(Modifier.size(7.dp).background(Lime, CircleShape))
                            }
                            if (secure && sendEnabled) {
                                Icon(Icons.Outlined.Lock, null, tint = Lime, modifier = Modifier.size(12.dp))
                            }
                            Text(
                                subtitle,
                                color = if (online) Lime else Soft,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = if (online) FontWeight.SemiBold else FontWeight.Medium
                            )
                        }
                    }
                    IconButton(onClick = { searching = true }) { Icon(Icons.Default.Search, "Search this chat", tint = White) }
                    IconButton(onClick = controls) { Icon(Icons.Default.MoreVert, if (secure) "Contact details" else "Connection controls", tint = White) }
                }
                HorizontalDivider(color = Surface2.copy(alpha = 0.35f))
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
            LazyColumn(
                state = listState,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 14.dp)
            ) {
                item {
                    Row(
                        Modifier.fillMaxWidth().padding(bottom = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        HorizontalDivider(Modifier.weight(1f), color = Surface2.copy(alpha = 0.35f))
                        Text(
                            "TODAY",
                            color = Soft.copy(alpha = 0.65f),
                            style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 1.4.sp, fontWeight = FontWeight.SemiBold)
                        )
                        HorizontalDivider(Modifier.weight(1f), color = Surface2.copy(alpha = 0.35f))
                    }
                }
                if (messages.isEmpty()) item {
                    Column(Modifier.fillMaxWidth().padding(vertical = 48.dp, horizontal = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Icon(Icons.Outlined.Forum, null, tint = Lime, modifier = Modifier.size(40.dp))
                        Spacer(Modifier.height(14.dp))
                        Text("Say something.", style = MaterialTheme.typography.headlineMedium, color = White)
                        Text(
                            "Messages stay queued until a connection is available.",
                            color = Soft,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(top = 8.dp)
                        )
                    }
                }
                itemsIndexed(messages, key = { _, message -> message.id }) { index, message ->
                    val sameAsPrev = index > 0 && !messages[index - 1].notice && messages[index - 1].mine == message.mine && messages[index - 1].sender == message.sender
                    val sameAsNext = index < messages.lastIndex && !messages[index + 1].notice && messages[index + 1].mine == message.mine && messages[index + 1].sender == message.sender
                    if (index > 0) Spacer(Modifier.height(if (sameAsPrev) 4.dp else 14.dp))
                    if (message.notice) {
                        Box(Modifier.fillMaxWidth().padding(vertical = 4.dp), contentAlignment = Alignment.Center) {
                            Text(message.body, color = Soft, style = MaterialTheme.typography.labelMedium, textAlign = TextAlign.Center)
                        }
                        return@itemsIndexed
                    }
                    MessageBubble(
                        message = message,
                        sameAsPrev = sameAsPrev,
                        sameAsNext = sameAsNext,
                        showMeta = !sameAsNext || message.failureReason != null || message.state.isNotEmpty(),
                        image = message.attachment?.let { images[it.id] },
                        details = { details(message.id) },
                        delete = onDelete?.takeIf { !preview && !message.notice }?.let { d -> { d(message) } },
                        openPhoto = { viewing = it },
                        selecting = selecting, chosen = message.id in chosen,
                        toggle = { chosen = if (message.id in chosen) chosen - message.id else chosen + message.id },
                        query = query, active = matches.getOrNull(matchAt) == index && query.isNotBlank()
                    )
                }
                if (!preview && (pending || messages.lastOrNull()?.failureReason != null || status.contains("permission", true))) item {
                    Text(status, style = MaterialTheme.typography.bodySmall, color = Soft,
                        modifier = Modifier.padding(vertical = 12.dp).semantics { liveRegion = LiveRegionMode.Polite })
                }
            }
            if (awayFromBottom && !selecting) {
                Box(Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 12.dp)) {
                    SmallFloatingActionButton(
                        onClick = { scope.launch { listState.scrollToItem(messages.size); followBottom = true; seen = messages.size } },
                        containerColor = Surface2, contentColor = White, shape = CircleShape, modifier = Modifier.size(48.dp)
                    ) { Icon(Icons.Default.KeyboardArrowDown, if (fresh > 0) "Jump to latest, $fresh new" else "Jump to latest") }
                    if (fresh > 0) Box(Modifier.align(Alignment.TopEnd).offset(x = 6.dp, y = (-6).dp).defaultMinSize(minWidth = 22.dp, minHeight = 22.dp).background(Lime, CircleShape).padding(horizontal = 5.dp), contentAlignment = Alignment.Center) {
                        Text(if (fresh > 99) "99+" else "$fresh", color = Ink, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold)
                    }
                }
            }
            }
            if (preview) Text("Preview only · Sending is disabled", style = MaterialTheme.typography.labelMedium, color = Soft.copy(alpha = 0.7f),
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 4.dp))
            if (secure && !sendEnabled) Text(status, color = Soft, modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp))
            if (!preview) AttachmentNotice()
            Composer(draft = if (preview) "" else draft, onDraft = onDraft, pending = pending, enabled = !preview && sendEnabled, send = send, maxBytes = maxBytes,
                onPhoto = if (preview) null else onPhoto)
        }
        if (confirmDelete && onDelete != null) AlertDialog(
            onDismissRequest = { confirmDelete = false },
            containerColor = Surface, titleContentColor = White, textContentColor = Soft,
            title = { Text(if (chosen.size == 1) "Delete this message?" else "Delete ${chosen.size} messages?") },
            text = { Text("They are removed from this phone only. Nobody else is told, and other phones keep their copies.") },
            confirmButton = { TextButton(onClick = {
                confirmDelete = false
                messages.filter { it.id in chosen && !it.notice }.forEach(onDelete)
                chosen = emptySet()
            }) { Text("Delete") } },
            dismissButton = { TextButton(onClick = { confirmDelete = false }, colors = ButtonDefaults.textButtonColors(contentColor = Soft)) { Text("Cancel") } }
        )
    }
}

/** Small, centred, muted label where the day changes. A heading, so screen readers can jump between days. */
@Composable
private fun DaySeparator(label: String) {
    Box(Modifier.fillMaxWidth().padding(vertical = 4.dp), contentAlignment = Alignment.Center) {
        Text(label, color = Soft, style = MaterialTheme.typography.labelMedium, modifier = Modifier.semantics { heading() })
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
    details: () -> Unit,
    delete: (() -> Unit)? = null,
    openPhoto: (ImageBitmap) -> Unit = {},
    selecting: Boolean = false,
    chosen: Boolean = false,
    toggle: () -> Unit = {},
    query: String = "",
    active: Boolean = false
) {
    var menu by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    val context = androidx.compose.ui.platform.LocalContext.current
    Column(Modifier.fillMaxWidth().background(if (chosen) Lime.copy(alpha = 0.12f) else Color.Transparent).semantics { selected = chosen },
        horizontalAlignment = if (message.mine) Alignment.End else Alignment.Start) {
        if (message.sender != null && !sameAsPrev) {
            Text(message.sender, color = Lime, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(start = 6.dp, bottom = 2.dp))
        }
        val file = message.fileName != null
        val photo = message.attachment?.takeIf { it.kind == 1 }
        val bubble = RoundedCornerShape(
            topStart = if (!message.mine && sameAsPrev) 8.dp else 20.dp,
            topEnd = if (message.mine && sameAsPrev) 8.dp else 20.dp,
            bottomStart = if (!message.mine) (if (sameAsNext) 8.dp else 6.dp) else 20.dp,
            bottomEnd = if (message.mine) (if (sameAsNext) 8.dp else 6.dp) else 20.dp
        )
        val surfaceColor = Color(0xFF161C2B)
        val modifier = if (file) {
            Modifier.clip(bubble)
                .background(surfaceColor, bubble)
                .border(1.dp, Blue.copy(alpha = 0.5f), bubble)
        } else if (message.mine) {
            Modifier.clip(bubble).background(LimeBrush, bubble)
        } else {
            Modifier.clip(bubble)
                .background(surfaceColor, bubble)
                .border(1.dp, Color.White.copy(alpha = 0.08f), bubble)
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
            // Copy only offers text: a photo with no caption has none.
            val copyable = messageCopyText(message)
            Box {
            Column(
                Modifier.widthIn(max = if (message.mine) 268.dp else 286.dp)
                    .then(modifier)
                    .combinedClickable(
                        // A tap opens a photo full screen; a tap on text does nothing. Long press shows Copy and Message details.
                        onClickLabel = if (photo != null && image != null) "Open photo" else null,
                        onLongClickLabel = "Message options",
                        onLongClick = { if (selecting) toggle() else menu = true },
                        onClick = { if (selecting) toggle() else if (photo != null && image != null) openPhoto(image) }
                    )
                    .padding(horizontal = 15.dp, vertical = 10.dp)
            ) {
                if (photo != null) {
                    val frame = RoundedCornerShape(14.dp)
                    if (image != null) {
                        androidx.compose.foundation.Image(
                            image, "Photo",
                            Modifier.widthIn(max = 240.dp).heightIn(max = 300.dp).clip(frame),
                            contentScale = ContentScale.Fit
                        )
                    } else {
                        Box(Modifier.size(width = 200.dp, height = 140.dp).clip(frame).background(Surface2.copy(alpha = 0.5f)), contentAlignment = Alignment.Center) {
                            Text(
                                when {
                                    photo.ready -> "Opening photo…"
                                    photo.noSpace -> "Not saved · attachment storage is full"
                                    photo.state == 0 -> "Photo not available"
                                    else -> "Receiving photo · ${if (photo.encryptedSize > 0) photo.received * 100 / photo.encryptedSize else 0}%"
                                },
                                color = if (message.mine) White else Soft, style = MaterialTheme.typography.labelMedium
                            )
                        }
                    }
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
                            Text(message.fileName.orEmpty(), color = White, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                            Text(message.fileSize.orEmpty(), color = Soft, style = MaterialTheme.typography.labelMedium)
                        }
                    }
                } else {
                    Text(
                        messageText(message.body, if (message.mine) Ink else Lime, query, active, Coral.copy(alpha = 0.35f), Coral),
                        color = if (message.mine) Ink else White,
                        style = MaterialTheme.typography.bodyLarge.copy(
                            fontWeight = if (message.mine) FontWeight.Medium else FontWeight.Normal
                        )
                    )
                }
            }
            if (confirmDelete && delete != null) AlertDialog(
                onDismissRequest = { confirmDelete = false },
                containerColor = Surface,
                titleContentColor = White,
                textContentColor = Soft,
                title = { Text("Delete this message?") },
                text = { Text("It is removed from this phone only. Nobody else is told, and other phones keep their copies.") },
                confirmButton = { TextButton(onClick = { confirmDelete = false; delete() }) { Text("Delete") } },
                dismissButton = { TextButton(onClick = { confirmDelete = false }, colors = ButtonDefaults.textButtonColors(contentColor = Soft)) { Text("Cancel") } }
            )
            DropdownMenu(
                expanded = menu,
                onDismissRequest = { menu = false },
                shape = RoundedCornerShape(18.dp),
                containerColor = Surface2,
                tonalElevation = 0.dp,
                shadowElevation = 12.dp
            ) {
                if (copyable != null) MessageMenuItem(Icons.Outlined.ContentCopy, "Copy") {
                    menu = false
                    clipboard.setText(androidx.compose.ui.text.AnnotatedString(copyable))
                    android.widget.Toast.makeText(context, "Message copied", android.widget.Toast.LENGTH_SHORT).show()
                }
                MessageMenuItem(Icons.Outlined.CheckCircleOutline, "Select") { menu = false; toggle() }
                MessageMenuItem(Icons.Outlined.Info, "Message details") { menu = false; details() }
                if (delete != null) MessageMenuItem(Icons.Outlined.Delete, "Delete for me") { menu = false; confirmDelete = true }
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
                        color = if (message.failureReason != null) Coral else Soft,
                        style = MaterialTheme.typography.labelSmall
                    )
                }
                if (message.createdAt > 0) {
                    Text(
                        messageTime(if (file) message.recipientReceiptAt ?: message.acknowledgedAt ?: message.createdAt else message.createdAt),
                        color = Soft.copy(alpha = 0.7f),
                        style = MaterialTheme.typography.labelSmall.copy(fontSize = 11.sp)
                    )
                }
            }
        }
    }
}

@Composable
private fun DeliveryGlyph(delivered: Boolean, sent: Boolean, failed: Boolean) {
    if (failed) {
        Icon(Icons.Outlined.ErrorOutline, "Send not confirmed", tint = Coral, modifier = Modifier.size(16.dp))
        return
    }
    val label = when {
        delivered -> "Delivered"
        sent -> "Sent"
        else -> "Waiting to send"
    }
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
                drawCircle(Lime.copy(alpha = 0.16f), radius = radius, center = center)
                drawCircle(Lime.copy(alpha = 0.6f), radius = radius - 0.5.dp.toPx(), center = center, style = Stroke(1.dp.toPx()))
                val check = Path().apply {
                    moveTo(0.29f * s, 0.52f * s)
                    lineTo(0.43f * s, 0.66f * s)
                    lineTo(0.72f * s, 0.35f * s)
                }
                drawPath(check, Lime, style = style)
            }
            else -> {
                drawCircle(Surface, radius = radius, center = center)
                drawCircle(Soft.copy(alpha = 0.45f), radius = radius - 0.5.dp.toPx(), center = center, style = Stroke(1.dp.toPx()))
                drawLine(Soft.copy(alpha = 0.75f), center, Offset(center.x, center.y - radius * 0.45f), strokeWidth = 1.4.dp.toPx(), cap = StrokeCap.Round)
                drawLine(Soft.copy(alpha = 0.75f), center, Offset(center.x + radius * 0.38f, center.y + radius * 0.12f), strokeWidth = 1.4.dp.toPx(), cap = StrokeCap.Round)
            }
        }
    }
}

/** One paperclip that opens a small menu: Photo and File, each only where it can be sent. */
@Composable
private fun AttachMenu(actions: AttachmentActions?, onPhoto: (() -> Unit)?, enabled: Boolean) {
    if (actions == null && onPhoto == null) return
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }, enabled = enabled, modifier = Modifier.size(48.dp)) {
            Icon(Icons.Outlined.AttachFile, "Attach", tint = if (enabled) Lime else Soft)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, containerColor = Surface2) {
            if (onPhoto != null) DropdownMenuItem(
                text = { Text("Photo", color = White) },
                leadingIcon = { Icon(Icons.Outlined.Image, null, tint = Lime) },
                onClick = { open = false; onPhoto() }
            )
            if (actions != null) DropdownMenuItem(
                text = { Text("File", color = White) },
                leadingIcon = { Icon(Icons.Outlined.Description, null, tint = Lime) },
                onClick = { open = false; actions.pickFile() }
            )
        }
    }
}

@Composable
private fun Composer(draft: String, onDraft: (String) -> Unit, pending: Boolean, enabled: Boolean, send: () -> Unit, maxBytes: Int, onPhoto: (() -> Unit)? = null) {
    val bytes = draft.toByteArray(Charsets.UTF_8).size
    val canSend = enabled && bytes in 1..maxBytes && !pending
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(20.dp)
    val voice = rememberVoiceState()
    val actions = LocalAttachmentActions.current
    val borderColour = when {
        bytes > maxBytes -> Coral
        focused -> Lime.copy(alpha = 0.6f)
        else -> Color.White.copy(alpha = 0.08f)
    }
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
        VoiceStrip(voice, enabled && !pending)
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            AttachMenu(actions, onPhoto, enabled && !pending && !voice.recording)
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clip(shape)
                    .background(Color(0xFF131823), shape)
                    .border(1.dp, borderColour, shape)
                    .padding(horizontal = 4.dp)
            ) {
                TextField(
                    value = draft,
                    onValueChange = onDraft,
                    enabled = enabled,
                    placeholder = { Text("Message…", color = Soft.copy(alpha = 0.65f)) },
                    singleLine = false,
                    maxLines = 4,
                    isError = bytes > maxBytes,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = { if (canSend) send() }),
                    colors = TextFieldDefaults.colors(
                        focusedTextColor = White,
                        unfocusedTextColor = White,
                        disabledTextColor = Soft,
                        focusedContainerColor = Color.Transparent,
                        unfocusedContainerColor = Color.Transparent,
                        disabledContainerColor = Color.Transparent,
                        errorContainerColor = Color.Transparent,
                        focusedIndicatorColor = Color.Transparent,
                        unfocusedIndicatorColor = Color.Transparent,
                        disabledIndicatorColor = Color.Transparent,
                        errorIndicatorColor = Color.Transparent,
                        cursorColor = Lime
                    ),
                    modifier = Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }
                )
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
                    disabledContainerColor = Surface2,
                    disabledContentColor = Soft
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
                color = if (bytes > maxBytes) Coral else Soft,
                style = MaterialTheme.typography.labelMedium,
                modifier = Modifier.padding(start = 10.dp, top = 6.dp)
            )
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun ConversationScreenPreview() {
    YapTheme {
        ConversationScreen(
            chat = previewChats[0],
            messages = previewConversation("ravi"),
            preview = false,
            draft = "See you soon!",
            onDraft = {},
            pending = false,
            status = "Connected",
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

/** One row of the long-press menu: a lime icon in a soft circle, then the label. */
@Composable
private fun MessageMenuItem(icon: ImageVector, label: String, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(label, color = White, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium) },
        leadingIcon = {
            Box(
                Modifier.size(34.dp).background(Lime.copy(alpha = 0.14f), CircleShape),
                contentAlignment = Alignment.Center
            ) { Icon(icon, contentDescription = null, tint = Lime, modifier = Modifier.size(18.dp)) }
        },
        onClick = onClick,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
        modifier = Modifier.heightIn(min = 52.dp).widthIn(min = 210.dp)
    )
}
