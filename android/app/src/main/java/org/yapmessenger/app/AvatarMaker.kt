package org.yapmessenger.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeOut
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.core.view.WindowCompat
import android.os.Build
import android.view.WindowManager
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.window.DialogProperties

/**
 * "Make your avatar": a full screen over the picker. [onDone] hands back the finished avatar,
 * [onUseInitials] hands back just its accent (the person goes back to initials) and [onClose]
 * discards every change.
 */
@Composable
internal fun AvatarMaker(
    initial: AvatarSpec,
    reduceMotion: Boolean,
    onDone: (AvatarSpec) -> Unit,
    onUseInitials: (accent: Int) -> Unit,
    onClose: () -> Unit
) {
    // The maker opens in a dialog window. Phones place that window differently (on Android 15 it
    // sits below the status bar at full screen height, so its bottom hangs under the gesture bar)
    // and report no bar sizes inside it. So measure where the window really is and pad the top
    // and bottom by however much of it the status and navigation bars cover.
    val activityView = LocalView.current.rootView
    // Closing waits for the sheet to drop and the screen to fade, then tells the caller (which removes this dialog).
    val motion = yapMotionAllowed() && !reduceMotion
    val visible = remember { MutableTransitionState(!motion).apply { targetState = true } }
    val scope = rememberCoroutineScope()
    fun finish(then: () -> Unit) {
        if (!motion) { then(); return }
        if (!visible.targetState) return
        visible.targetState = false
        scope.launch {
            snapshotFlow { visible.currentState }.first { !it }
            then()
        }
    }
    Dialog(
        onDismissRequest = { finish(onClose) },
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)
    ) {
        val (measure, covered) = rememberDialogBarCover(activityView)
        RiseIn(visible, motion) {
            Box(measure) {
                AvatarMakerContent(
                    initial, onDone = { spec -> finish { onDone(spec) } }, onUseInitials = { accent -> finish { onUseInitials(accent) } },
                    onClose = { finish(onClose) }, covered.first, covered.second
                )
            }
        }
    }
}

/** The sheet springs up from the bottom like the app's other pushed pages, and drops away with a fade on the way out. Nothing moves with motion off. */
@Composable
private fun RiseIn(visible: MutableTransitionState<Boolean>, motion: Boolean, content: @Composable () -> Unit) {
    if (!motion) {
        content()
        return
    }
    AnimatedVisibility(visibleState = visible, enter = EnterTransition.None, exit = fadeOut(YapMotion.exitTween(YapMotion.SheetExit))) {
        CompositionLocalProvider(LocalScreenAnimation provides this, LocalSheetMotion provides SheetMotion(rises = true, drops = true)) { content() }
    }
}

@Composable
internal fun AvatarMakerContent(
    initial: AvatarSpec,
    onDone: (AvatarSpec) -> Unit,
    onUseInitials: (accent: Int) -> Unit,
    onClose: () -> Unit,
    statusBar: Dp = 0.dp,
    navigationBar: Dp = 0.dp
) {
    var code by rememberSaveable { mutableStateOf(initial.encode()) }
    var tabIndex by rememberSaveable { mutableIntStateOf(AvatarCategory.Face.ordinal) }
    val spec = remember(code) { AvatarSpec.decode(code) ?: initial }
    val category = AvatarCategory.entries[tabIndex]

    Box(Modifier.fillMaxSize().background(YapSheetPalette.StageInk).padding(top = statusBar)) {
        Column(Modifier.fillMaxSize()) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                IconButton(onClick = onClose, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Default.Close, contentDescription = "Close", tint = YapSheetPalette.StageText)
                }
                Text(
                    "Make your avatar",
                    color = YapSheetPalette.StageText,
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.Bold,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.weight(1f)
                )
                IconButton(onClick = { code = spec.shuffled().encode() }, modifier = Modifier.size(48.dp)) {
                    Icon(Icons.Default.Shuffle, contentDescription = "Shuffle", tint = YapSheetPalette.StageText)
                }
            }
            Box(Modifier.fillMaxWidth().padding(vertical = 8.dp), contentAlignment = Alignment.Center) {
                AvatarPicture(
                    spec,
                    Modifier.size(144.dp).clip(CircleShape).testTag("avatar-preview").semantics { contentDescription = spec.describe() }
                )
            }
            YapSheetSurface(showHandle = true, rise = true) {
                Column(Modifier.fillMaxSize()) {
                    LazyRow(
                        modifier = Modifier.testTag("avatar-tabs"),
                        contentPadding = PaddingValues(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        itemsIndexed(AvatarCategory.entries, key = { _, c -> c.ordinal }) { i, c ->
                            val on = i == tabIndex
                            Box(
                                Modifier.heightIn(min = 48.dp)
                                    .selectable(on, role = Role.Tab) { tabIndex = i },
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    c.label,
                                    style = MaterialTheme.typography.labelLarge,
                                    fontWeight = FontWeight.SemiBold,
                                    color = if (on) Ink else YapSheetPalette.SheetMuted,
                                    modifier = Modifier
                                        .clip(YapShapes.Small)
                                        .background(if (on) Lime else YapSheetPalette.SheetSurface)
                                        .padding(horizontal = 14.dp, vertical = 8.dp)
                                )
                            }
                        }
                    }
                    androidx.compose.runtime.key(category) {
                        LazyVerticalGrid(
                            columns = GridCells.Fixed(4),
                            modifier = Modifier.weight(1f).fillMaxWidth().testTag("avatar-options"),
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp)
                        ) {
                            itemsIndexed(category.displayOrder) { _, value ->
                                val label = category.options[value]
                                OptionCell(category, value, label, spec, selected = category.read(spec) == value) {
                                    code = spec.with(category, value).encode()
                                }
                            }
                        }
                    }
                    Column(Modifier.padding(horizontal = 16.dp).padding(bottom = 16.dp + navigationBar)) {
                        TextButton(
                            onClick = { onUseInitials(spec.accent) },
                            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        ) {
                            Text("Use initials instead", color = YapSheetPalette.SheetMuted, fontWeight = FontWeight.SemiBold)
                        }
                        YapSheetPrimaryButton(label = "Done", onClick = { onDone(spec) }, modifier = Modifier.testTag("avatar-done"))
                    }
                }
            }
        }
    }
}

/** One choice: the current avatar with this option applied, ringed in lime when it is the one in use. */
@Composable
private fun OptionCell(category: AvatarCategory, value: Int, label: String, spec: AvatarSpec, selected: Boolean, onPick: () -> Unit) {
    val shown = remember(spec, category, value) { spec.with(category, value) }
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clip(YapShapes.Small)
            .selectable(selected, role = Role.RadioButton, onClick = onPick)
            .semantics { contentDescription = "${category.label}: $label" }
            .padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Box(
            Modifier.size(72.dp)
                .then(if (selected) Modifier.border(3.dp, Lime, CircleShape).padding(4.dp) else Modifier.padding(4.dp))
                .clip(CircleShape)
        ) {
            AvatarPicture(shown, Modifier.fillMaxSize())
        }
        Text(
            label,
            style = MaterialTheme.typography.labelSmall,
            lineHeight = 13.sp,
            textAlign = TextAlign.Center,
            maxLines = 2,
            color = if (selected) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            modifier = Modifier.padding(horizontal = 2.dp, vertical = 2.dp)
        )
    }
}
