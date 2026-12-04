package org.yapmessenger.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

/** A rounded card of list rows. Put [YapCardDivider] between the rows. */
@Composable
internal fun YapListCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier.fillMaxWidth()
            .clip(shape)
            .background(YapSheetPalette.SheetSurface, shape)
            .border(1.dp, YapSheetPalette.SheetBorder, shape)
            .padding(horizontal = 14.dp),
        content = content
    )
}

@Composable
internal fun YapCardDivider() {
    androidx.compose.material3.HorizontalDivider(color = YapSheetPalette.SheetDivider)
}

/**
 * A round icon button with a short label under it, for a row of equal actions on the dark stage. The whole
 * column is the touch target. [primary] makes it lime, the main thing to do on the screen.
 */
@Composable
internal fun YapRoundAction(
    icon: ImageVector,
    label: String,
    primary: Boolean = false,
    modifier: Modifier = Modifier,
    onClick: () -> Unit
) {
    Column(
        modifier
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(16.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        Box(
            Modifier.size(52.dp)
                .clip(CircleShape)
                .background(if (primary) Lime else YapSheetPalette.StageCard)
                .border(1.dp, if (primary) Lime else YapSheetPalette.StageBorder, CircleShape),
            contentAlignment = Alignment.Center
        ) {
            Icon(icon, contentDescription = null, tint = if (primary) Ink else YapSheetPalette.StageText, modifier = Modifier.size(22.dp))
        }
        Text(
            label,
            color = YapSheetPalette.StageText,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis
        )
    }
}

/**
 * A single-line segmented control. The segments share the width equally; with a big font size they keep
 * their natural width and the row scrolls sideways, so a label never wraps or clips.
 */
@Composable
internal fun YapSegmented(
    options: List<Pair<String, Boolean>>,
    modifier: Modifier = Modifier,
    onPick: (Int) -> Unit
) {
    val roomy = LocalDensity.current.fontScale <= 1.3f
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier.fillMaxWidth()
            .clip(shape)
            .background(YapSheetPalette.SheetWhite, shape)
            .border(1.dp, YapSheetPalette.SheetBorder, shape)
            .then(if (roomy) Modifier else Modifier.horizontalScroll(rememberScrollState()))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp)
    ) {
        options.forEachIndexed { i, (label, selected) ->
            Box(
                Modifier.then(if (roomy) Modifier.weight(1f) else Modifier.widthIn(min = 64.dp))
                    .heightIn(min = 48.dp)
                    .clip(RoundedCornerShape(11.dp))
                    .background(if (selected) YapSheetPalette.PillActiveBg else androidx.compose.ui.graphics.Color.Transparent)
                    .selectable(selected = selected, role = Role.RadioButton) { onPick(i) }
                    .padding(horizontal = 10.dp),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    label,
                    color = if (selected) YapSheetPalette.PillActiveText else YapSheetPalette.SheetInk,
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                    softWrap = false
                )
            }
        }
    }
}
