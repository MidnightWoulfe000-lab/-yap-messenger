package org.yapmessenger.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

private const val PhotosShown = 9
private const val FilesShown = 4

/** Photos and files shared in a chat, newest first. Voice notes and automatic profile pictures are not media. */
internal fun sharedPhotos(messages: List<ChatMessage>): List<AttachmentRef> =
    messages.mapNotNull { it.attachment }.filter { it.kind == 1 && it.name != AvatarFileName }.reversed()

internal fun sharedFiles(messages: List<ChatMessage>): List<ChatMessage> =
    messages.filter { m -> m.attachment?.let { it.kind != 1 && it.kind != 2 } == true }.reversed()

/** One line for the row: how many photos and files, or that nothing has been shared yet. */
internal fun mediaSummary(photos: Int, files: Int): String {
    if (photos == 0 && files == 0) return "Nothing shared yet"
    val parts = listOfNotNull(
        if (photos > 0) "$photos photo" + if (photos == 1) "" else "s" else null,
        if (files > 0) "$files file" + if (files == 1) "" else "s" else null
    )
    return parts.joinToString(" · ")
}

/**
 * "Media and files" for a contact or group as a single row with a chevron. It opens a sheet with a grid of photos and a
 * list of files, which open the same viewers as the chat. With nothing shared the row says so and does not open.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MediaAndFilesRow(messages: List<ChatMessage>, images: Map<String, ImageBitmap>) {
    val photos = remember(messages, images) { sharedPhotos(messages).filter { images[it.id] != null }.size }
    val files = remember(messages) { sharedFiles(messages).size }
    var open by remember { mutableStateOf(false) }
    val any = photos > 0 || files > 0
    YapSheetActionRow(
        title = "Media and files",
        subtitle = mediaSummary(photos, files),
        icon = Icons.Outlined.PhotoLibrary,
        onClick = if (any) ({ open = true }) else null
    )
    if (open) ModalBottomSheet(
        onDismissRequest = { open = false },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = YapSheetPalette.SheetWhite,
        contentColor = YapSheetPalette.SheetInk,
        dragHandle = { BottomSheetDefaults.DragHandle(color = YapSheetPalette.SheetHandle) }
    ) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp).padding(bottom = 24.dp)) {
            MediaAndFiles(messages, images)
        }
    }
}

/** The photos and files themselves: a grid of photos and a list of files. */
@Composable
internal fun MediaAndFiles(messages: List<ChatMessage>, images: Map<String, ImageBitmap>) {
    val photos = remember(messages) { sharedPhotos(messages).filter { images[it.id] != null } }
    val files = remember(messages) { sharedFiles(messages) }
    var viewing by remember { mutableStateOf<ImageBitmap?>(null) }
    var allPhotos by remember { mutableStateOf(false) }
    var allFiles by remember { mutableStateOf(false) }
    viewing?.let { PhotoViewer(it) { viewing = null } }
    FormCard("Media and files") {
        if (photos.isEmpty() && files.isEmpty()) {
            Text(
                "Photos and files you share in this chat appear here.",
                color = YapSheetPalette.SheetMuted,
                style = MaterialTheme.typography.bodyMedium
            )
            return@FormCard
        }
        (if (allPhotos) photos else photos.take(PhotosShown)).chunked(3).forEach { row ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                row.forEach { a ->
                    val bitmap = images.getValue(a.id)
                    Image(
                        bitmap,
                        "Photo, tap to open",
                        Modifier.weight(1f).aspectRatio(1f).clip(RoundedCornerShape(10.dp))
                            .clickable(onClickLabel = "Open photo", role = Role.Button) { viewing = bitmap },
                        contentScale = ContentScale.Crop
                    )
                }
                repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
        if (photos.size > PhotosShown) TextButton({ allPhotos = !allPhotos }, Modifier.heightIn(min = 48.dp)) {
            Text(
                if (allPhotos) "Show fewer photos" else "Show all ${photos.size} photos",
                color = YapSheetPalette.PillActiveText,
                fontWeight = FontWeight.SemiBold
            )
        }
        (if (allFiles) files else files.take(FilesShown)).forEach { m ->
            Box(Modifier.fillMaxWidth().heightIn(min = 48.dp)) { AttachmentBubbleContent(m.attachment!!, m.mine, m.sender) }
        }
        if (files.size > FilesShown) TextButton({ allFiles = !allFiles }, Modifier.heightIn(min = 48.dp)) {
            Text(
                if (allFiles) "Show fewer files" else "Show all ${files.size} files",
                color = YapSheetPalette.PillActiveText,
                fontWeight = FontWeight.SemiBold
            )
        }
    }
}
