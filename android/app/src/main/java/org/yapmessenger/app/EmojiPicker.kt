package org.yapmessenger.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Code point ranges that hold emoji. The picker shows only the ones this phone can draw. */
private val EmojiRanges = listOf(0x1F600..0x1F64F, 0x1F900..0x1F9FF, 0x1F300..0x1F5FF, 0x1F680..0x1F6FF, 0x1FA70..0x1FAFF, 0x2600..0x27BF, 0x2B00..0x2BFF)

/** Every emoji in [EmojiRanges] that [canDraw] says this phone can show. Symbols from the older blocks get the emoji form (FE0F). */
internal fun availableEmoji(canDraw: (String) -> Boolean): List<String> = EmojiRanges.flatMap { range ->
    range.mapNotNull { cp ->
        val plain = String(Character.toChars(cp))
        val emoji = if (cp < 0x1F000) plain + "️" else plain
        emoji.takeIf { canDraw(it) && isSingleEmoji(it) }
    }
}

/** Any emoji for a reaction: a grid of the ones this phone can draw, and a box to type or paste one (skin tones, families and so on). */
@Composable
internal fun EmojiPickerDialog(dismiss: () -> Unit, pick: (String) -> Unit) {
    var typed by remember { mutableStateOf("") }
    val valid = isSingleEmoji(typed.trim())
    AlertDialog(
        onDismissRequest = dismiss,
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Choose an emoji") },
        text = {
            Column {
                OutlinedTextField(
                    typed, { typed = it.take(40) }, singleLine = true,
                    label = { Text("Type or paste one emoji") },
                    isError = typed.isNotBlank() && !valid,
                    supportingText = { if (typed.isNotBlank() && !valid) Text("That isn't a single emoji") },
                    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { if (valid) pick(typed.trim()) }),
                    modifier = Modifier.fillMaxWidth()
                )
                Spacer(Modifier.height(8.dp))
                EmojiGrid("React", Modifier.heightIn(max = 300.dp), pick = pick)
            }
        },
        confirmButton = {
            TextButton(onClick = { pick(typed.trim()) }, enabled = valid, modifier = Modifier.heightIn(min = 48.dp)) { Text("React", fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = dismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
}

/** Every emoji this phone can draw, 48dp each. [verb] starts what a screen reader says for one. */
@Composable
internal fun EmojiGrid(verb: String, modifier: Modifier, colour: Color = Color.Unspecified, padding: PaddingValues = PaddingValues(), pick: (String) -> Unit) {
    val all = remember { val paint = android.graphics.Paint(); availableEmoji { paint.hasGlyph(it) } }
    LazyVerticalGrid(GridCells.Adaptive(48.dp), modifier, contentPadding = padding) {
        items(all, key = { it }) { emoji ->
            Box(
                Modifier.size(48.dp).clickable(role = Role.Button) { pick(emoji) }.semantics { contentDescription = "$verb $emoji" },
                contentAlignment = Alignment.Center
            ) { Text(emoji, fontSize = YapType.Emoji, color = colour) }
        }
    }
}
