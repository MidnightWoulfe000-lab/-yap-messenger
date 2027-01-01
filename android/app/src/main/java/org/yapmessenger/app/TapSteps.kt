package org.yapmessenger.app

import android.os.Build
import android.provider.Settings
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.LinearEasing
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Nfc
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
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

/** Inviting someone into a group: one hold, then their request arrives (owner decision, 4 December 2026). */
internal enum class InvitePhase { Tap, Connecting, Received }

/** Joining a group: one hold, then the request goes by itself. */
internal enum class JoinPhase { Tap, Connecting, Sent }

/** What went wrong, how to fix it, and a way to turn NFC on when that is the problem. */
@Composable
internal fun TapProblemCard(problem: TapProblem, openNfcSettings: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().clip(YapShapes.Small).background(Coral.copy(alpha = 0.16f)).padding(12.dp),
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
