package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** A clip shorter than this is thrown away. */
internal const val ClipMinMs = 1_000L

internal enum class CapturePhase { Idle, TakingPhoto, Starting, Recording }

/** What the camera screen has to do next. */
internal sealed interface CaptureStep {
    data object Nothing : CaptureStep
    data object TakePhoto : CaptureStep
    data object StartRecording : CaptureStep
    data object AskMicrophone : CaptureStep
    /** Stop the recorder and keep the clip. */
    data object KeepClip : CaptureStep
    /** Stop the recorder and delete what it wrote; [message] says why, when there is something to say. */
    data class DropClip(val message: String?) : CaptureStep
}

/**
 * Tap, hold and record for the one capture button. It knows nothing of the camera: each call says what happened and answers with
 * what to do. The clock is injected (milliseconds that only go forwards). A second stop, from the finger lifting after the limit
 * or the other way round, finds the phase Idle and does nothing.
 */
internal class FlareCaptureControl(private val now: () -> Long) {
    var phase by mutableStateOf(CapturePhase.Idle); private set
    /** When the recorder reported that frames are being recorded. */
    private var startedAt = 0L

    fun tap(): CaptureStep = if (phase != CapturePhase.Idle) CaptureStep.Nothing else {
        phase = CapturePhase.TakingPhoto; CaptureStep.TakePhoto
    }

    fun photoDone() { if (phase == CapturePhase.TakingPhoto) phase = CapturePhase.Idle }

    /** A long press, or "Start a clip". [canRecord] is false where the phone has no suitable encoder. */
    fun hold(canRecord: Boolean, microphoneUndecided: Boolean): CaptureStep = when {
        phase != CapturePhase.Idle || !canRecord -> CaptureStep.Nothing
        // The system's question interrupts the hold, so nothing is recorded this time.
        microphoneUndecided -> CaptureStep.AskMicrophone
        else -> { phase = CapturePhase.Starting; CaptureStep.StartRecording }
    }

    fun recorderStarted() { if (phase == CapturePhase.Starting) { startedAt = now(); phase = CapturePhase.Recording } }

    /** The finger lifted, or "Stop the clip" ([held] false). */
    fun release(held: Boolean = true): CaptureStep {
        val tooShort = if (held) TooShortHeld else TooShortStopped
        return when (phase) {
            CapturePhase.Starting -> { phase = CapturePhase.Idle; CaptureStep.DropClip(tooShort) }
            CapturePhase.Recording -> {
                val recorded = now() - startedAt
                phase = CapturePhase.Idle
                if (recorded < ClipMinMs) CaptureStep.DropClip(tooShort) else CaptureStep.KeepClip
            }
            else -> CaptureStep.Nothing
        }
    }

    /** The recorder stopped by itself at the 15-second limit. */
    fun limitReached(): CaptureStep = if (phase != CapturePhase.Recording && phase != CapturePhase.Starting) CaptureStep.Nothing else {
        phase = CapturePhase.Idle; CaptureStep.KeepClip
    }

    /** Back, leaving Yap, a call or a cancelled gesture. */
    fun cancel(): CaptureStep = when (phase) {
        CapturePhase.Starting, CapturePhase.Recording -> { phase = CapturePhase.Idle; CaptureStep.DropClip(null) }
        else -> CaptureStep.Nothing
    }

    /** The camera or recorder reported a failure. */
    fun failed() { phase = CapturePhase.Idle }

    fun recordedMs(): Long = if (phase != CapturePhase.Recording) 0 else (now() - startedAt).coerceIn(0, MaxMs)

    companion object {
        val MaxMs = FlareRules.CLIP_MAX_SECONDS * 1_000L
        const val TooShortHeld = "Hold for longer to record a clip."
        const val TooShortStopped = "That clip was too short. Record for at least a second."

        /** How far round the ring is, 0 to 1. With motion off it moves once a second. */
        fun ring(recordedMs: Long, motion: Boolean): Float {
            val ms = if (motion) recordedMs else recordedMs / 1_000L * 1_000L
            return (ms.toFloat() / MaxMs).coerceIn(0f, 1f)
        }
    }
}
