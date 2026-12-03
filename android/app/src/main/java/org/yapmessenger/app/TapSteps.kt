package org.yapmessenger.app

import android.os.Build
import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.outlined.Nfc
import androidx.compose.material.icons.outlined.QrCode2
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay

/** What went wrong with a tap, in the words the person sees. */
internal enum class TapProblem(val what: String, val fix: String) {
    NfcOff("NFC is turned off on this phone.", "Turn it on, then hold the phones together again."),
    NoNfc("This phone can't tap.", "Use the QR code instead."),
    PulledApart("The phones moved apart too soon.", "Hold them together a little longer."),
    WrongPhone("That tap came from the wrong phone, or at the wrong step.", "Check the other phone is on the matching screen, then hold the phones together again."),
    TimedOut("Nothing has been tapped yet.", "Hold the phones back to back, or use the QR code instead.")
}

internal fun tapProblemOf(read: NfcRead): TapProblem? = when (read) {
    is NfcRead.Got -> null
    NfcRead.WrongPhone -> TapProblem.WrongPhone
    NfcRead.PulledApart -> TapProblem.PulledApart
}

/** The one problem to show: the phone's own NFC state first, then the last bad tap, then a timeout. */
internal fun currentTapProblem(nfc: NfcState, read: TapProblem?, timedOut: Boolean): TapProblem? = when {
    nfc == NfcState.None -> TapProblem.NoNfc
    nfc == NfcState.Off -> TapProblem.NfcOff
    read != null -> read
    timedOut -> TapProblem.TimedOut
    else -> null
}

/** Holds the last bad tap and the "nothing yet" timeout for the step being shown. */
internal class TapTracker {
    var read by mutableStateOf<TapProblem?>(null)
    var timedOut by mutableStateOf(false)
    fun onResult(result: NfcRead) { read = tapProblemOf(result); timedOut = false }
}

/** Starts afresh whenever [stepKey] changes. If still [waiting] after [timeoutMs], says nothing has happened. */
@Composable
internal fun rememberTapTracker(stepKey: Any, waiting: Boolean, timeoutMs: Long = 45_000): TapTracker {
    val tracker = remember { TapTracker() }
    LaunchedEffect(stepKey, waiting) {
        tracker.read = null
        tracker.timedOut = false
        if (waiting) { delay(timeoutMs); tracker.timedOut = true }
    }
    return tracker
}

/** A short confirming buzz each time [step] moves on. Uses the view's haptics, so it needs no permission. */
@Composable
internal fun StepBuzz(step: Int) {
    val view = LocalView.current
    var seen by remember { mutableStateOf(step) }
    LaunchedEffect(step) {
        if (step > seen) {
            view.performHapticFeedback(if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.LONG_PRESS)
        }
        seen = step
    }
}

/** The words for one step. */
internal data class TapStepText(val number: Int, val of: Int, val title: String, val detail: String, val still: String)

internal enum class AdminPhase { First, Confirm, Second, Received }

internal fun adminStepText(phase: AdminPhase, newcomer: String): TapStepText = when (phase) {
    AdminPhase.First -> TapStepText(
        1, 2, "Hold the newcomer's phone against the back of yours.",
        "Their phone should be on Join a group.",
        "Your phone is reading: keep it still. They move their phone to yours."
    )
    AdminPhase.Confirm -> TapStepText(
        1, 2, "Check who this is.",
        "Step 2 starts once you add them.",
        "Keep your phones apart until you have decided."
    )
    AdminPhase.Second, AdminPhase.Received -> TapStepText(
        2, 2, "Hold your phone against the back of $newcomer's phone.",
        "Their phone reads yours now.",
        "$newcomer's phone is reading: they keep it still. You move your phone to theirs."
    )
}

internal enum class NewcomerPhase { First, Second }

internal fun newcomerStepText(phase: NewcomerPhase): TapStepText = when (phase) {
    NewcomerPhase.First -> TapStepText(
        1, 2, "Hold your phone against the back of the inviter's phone.",
        "Their phone should be on Invite to Group.",
        "Their phone is reading: they keep it still. You move your phone to theirs."
    )
    NewcomerPhase.Second -> TapStepText(
        2, 2, "Now hold the inviter's phone against the back of yours.",
        "Keep your phone on this screen.",
        "Your phone is reading: keep it still. They move their phone to yours."
    )
}

internal fun friendStepText(): TapStepText = TapStepText(
    1, 1, "Hold your phone against the back of your friend's phone.",
    "Both of you need Yap open on this screen.",
    "Both phones are waiting for the other. Keep them still until you feel a buzz and see your friend's name."
)

/** "Ravi", or "Someone" while we do not yet have a name. */
internal fun tapName(name: String?): String = name?.trim().orEmpty().ifEmpty { "Someone" }

/** The steps already done, the step now, what is going wrong, and the way out. */
@Composable
internal fun TapGuide(
    text: TapStepText,
    done: List<String>,
    problem: TapProblem?,
    otherMoves: Boolean,
    openNfcSettings: () -> Unit,
    qrLabel: String?,
    onQr: (() -> Unit)?,
    modifier: Modifier = Modifier
) {
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(20.dp))
            .background(YapSheetPalette.SheetSurface)
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp)
    ) {
        done.forEach { line ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Default.CheckCircle, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(20.dp))
                Spacer(Modifier.width(8.dp))
                Text(line, color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.titleSmall)
            }
        }
        Text(
            if (text.of > 1) "Step ${text.number} of ${text.of}" else "One step",
            color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.Bold
        )
        Text(text.title, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
        Text(text.detail, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { TapPhones(otherMoves) }
        Text(text.still, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium)
        if (problem != null) TapProblemCard(problem, openNfcSettings)
        if (qrLabel != null && onQr != null) TextButton(onClick = onQr, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
            Icon(Icons.Outlined.QrCode2, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text(qrLabel, color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
        }
    }
}

/** What went wrong, how to fix it, and a way to turn NFC on when that is the problem. */
@Composable
internal fun TapProblemCard(problem: TapProblem, openNfcSettings: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Coral.copy(alpha = 0.16f)).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp)
    ) {
        Text(problem.what, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall)
        Text(problem.fix, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium)
        if (problem == TapProblem.NfcOff) TextButton(onClick = openNfcSettings) {
            Icon(Icons.Outlined.Nfc, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(6.dp))
            Text("Turn on NFC", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
        }
    }
}

/**
 * Two phones back to back. The one that has to move is highlighted and nudges toward the other
 * (this phone is on the left). Still when the system's animations are off.
 */
@Composable
internal fun TapPhones(otherMoves: Boolean, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val still = remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
    val nudge = if (still) 0f else {
        val t = rememberInfiniteTransition(label = "tap nudge")
        val v by t.animateFloat(0f, 1f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Reverse), label = "nudge")
        v
    }
    Row(
        modifier.semantics { contentDescription = if (otherMoves) "Their phone moves to the back of yours" else "Your phone moves to the back of theirs" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        Phone("You", moving = !otherMoves, shift = if (!otherMoves) (-6 * nudge).dp else 0.dp)
        Phone("Them", moving = otherMoves, shift = if (otherMoves) (6 * nudge).dp else 0.dp)
    }
}

@Composable
private fun Phone(label: String, moving: Boolean, shift: androidx.compose.ui.unit.Dp) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier
                .offset(x = shift)
                .size(width = 46.dp, height = 78.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(if (moving) YapSheetPalette.PillActiveBg else YapSheetPalette.SheetWhite)
                .border(2.dp, if (moving) YapSheetPalette.PillActiveText else YapSheetPalette.SheetHandle, RoundedCornerShape(10.dp)),
            contentAlignment = Alignment.Center
        ) {
            Box(Modifier.size(14.dp).clip(RoundedCornerShape(50)).background(if (moving) YapSheetPalette.PillActiveText else YapSheetPalette.SheetHandle))
        }
        Spacer(Modifier.height(4.dp))
        Text(label, color = if (moving) YapSheetPalette.PillActiveText else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelSmall,
            fontWeight = if (moving) FontWeight.Bold else FontWeight.Normal)
    }
}

/** "Ravi wants to join Anfield Crew. Add them?" The admin's phone does not offer step 2 until they say yes. */
@Composable
internal fun TapAddGate(name: String, group: String, onAdd: () -> Unit, onCancel: () -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(YapSheetPalette.PillActiveBg).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Text("$name wants to join $group. Add them?", color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.titleMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            YapSheetPrimaryButton("Add", onAdd, Modifier.weight(1f))
            TextButton(onClick = onCancel, modifier = Modifier.weight(1f).heightIn(min = 54.dp)) {
                Text("Cancel", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

/** Steps already finished, each with its tick. */
@Composable
internal fun TapDoneCard(lines: List<String>, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(YapSheetPalette.PillActiveBg).padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)
    ) {
        lines.forEach { line ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Default.CheckCircle, null, tint = YapSheetPalette.PillActiveText, modifier = Modifier.size(22.dp))
                Spacer(Modifier.width(10.dp))
                Text(line, color = YapSheetPalette.PillActiveText, style = MaterialTheme.typography.titleMedium)
            }
        }
    }
}
