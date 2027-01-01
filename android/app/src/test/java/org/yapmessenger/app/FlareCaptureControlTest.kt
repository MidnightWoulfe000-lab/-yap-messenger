package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Test

class FlareCaptureControlTest {
    private var now = 5_000L
    private val control = FlareCaptureControl { now }

    private fun hold() = control.hold(canRecord = true, microphoneUndecided = false)
    private fun recording() { assertEquals(CaptureStep.StartRecording, hold()); control.recorderStarted() }

    @Test fun aTapTakesOnePhoto() {
        assertEquals(CaptureStep.TakePhoto, control.tap())
        assertEquals(CapturePhase.TakingPhoto, control.phase)
        assertEquals("a second tap waits for the first", CaptureStep.Nothing, control.tap())
        assertEquals(CaptureStep.Nothing, hold())
        control.photoDone()
        assertEquals(CapturePhase.Idle, control.phase)
    }

    @Test fun aHoldRecordsUntilTheFingerLifts() {
        recording()
        now += 4_000
        assertEquals(4_000L, control.recordedMs())
        assertEquals(CaptureStep.KeepClip, control.release())
        assertEquals(CapturePhase.Idle, control.phase)
    }

    @Test fun theTimeCountsFromWhenFramesAreRecordedNotFromTheFinger() {
        assertEquals(CaptureStep.StartRecording, hold())
        now += 800
        assertEquals(0L, control.recordedMs())
        control.recorderStarted()
        now += 900
        assertEquals(900L, control.recordedMs())
        assertEquals("under a second of picture", CaptureStep.DropClip(FlareCaptureControl.TooShortHeld), control.release())
    }

    @Test fun liftingBeforeRecordingStartsThrowsItAway() {
        assertEquals(CaptureStep.StartRecording, hold())
        assertEquals(CaptureStep.DropClip(FlareCaptureControl.TooShortHeld), control.release())
        control.recorderStarted()
        assertEquals("a late start is ignored", CapturePhase.Idle, control.phase)
    }

    @Test fun oneSecondIsEnough() {
        recording()
        now += ClipMinMs
        assertEquals(CaptureStep.KeepClip, control.release())
    }

    @Test fun stoppingWithoutHoldingSaysSoInItsOwnWords() {
        recording()
        now += 200
        assertEquals(CaptureStep.DropClip(FlareCaptureControl.TooShortStopped), control.release(held = false))
    }

    @Test fun theLimitKeepsTheClipAndLiftingAfterwardsDoesNothing() {
        recording()
        now += FlareCaptureControl.MaxMs
        assertEquals(CaptureStep.KeepClip, control.limitReached())
        assertEquals(CaptureStep.Nothing, control.release())
    }

    @Test fun liftingAsTheLimitArrivesStopsOnlyOnce() {
        recording()
        now += FlareCaptureControl.MaxMs
        assertEquals(CaptureStep.KeepClip, control.release())
        assertEquals(CaptureStep.Nothing, control.limitReached())
    }

    @Test fun cancellingDropsTheClipWithoutAMessage() {
        recording()
        now += 5_000
        assertEquals(CaptureStep.DropClip(null), control.cancel())
        assertEquals(CaptureStep.Nothing, control.release())
        assertEquals(CaptureStep.Nothing, control.cancel())
    }

    @Test fun theMicrophoneQuestionInterruptsTheHold() {
        assertEquals(CaptureStep.AskMicrophone, control.hold(canRecord = true, microphoneUndecided = true))
        assertEquals(CapturePhase.Idle, control.phase)
        assertEquals(CaptureStep.Nothing, control.release())
    }

    @Test fun withNoEncoderHoldingDoesNothing() {
        assertEquals(CaptureStep.Nothing, control.hold(canRecord = false, microphoneUndecided = true))
        assertEquals(CapturePhase.Idle, control.phase)
        assertEquals(CaptureStep.Nothing, control.release())
        assertEquals(CaptureStep.TakePhoto, control.tap())
    }

    @Test fun aRecorderFailureGoesBackToTheStart() {
        recording()
        control.failed()
        assertEquals(CaptureStep.Nothing, control.release())
        assertEquals(CaptureStep.TakePhoto, control.tap())
    }

    @Test fun theRingFillsOverFifteenSecondsAndStepsWithMotionOff() {
        assertEquals(0f, FlareCaptureControl.ring(0, true), 0f)
        assertEquals(0.5f, FlareCaptureControl.ring(7_500, true), 0.001f)
        assertEquals(7f / 15, FlareCaptureControl.ring(7_500, false), 0.001f)
        assertEquals(1f, FlareCaptureControl.ring(40_000, true), 0f)
    }
}
