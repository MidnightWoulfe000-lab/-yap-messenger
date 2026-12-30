package org.yapmessenger.app

import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import androidx.test.runner.AndroidJUnitRunner

/**
 * Pins the device settings the on-screen tests depend on, so a setting left on a shared emulator (large text, for
 * instance) cannot change which tests pass. The previous values are put back when the run ends.
 * Animations are off unless the run is started with `-e animations 1`. See docs/testing-android.md.
 */
class YapTestRunner : AndroidJUnitRunner() {
    private var animations = "0"
    private val before = mutableListOf<Pair<Pair<String, String>, String>>()

    override fun onCreate(arguments: Bundle?) {
        animations = arguments?.getString("animations") ?: animations
        super.onCreate(arguments)
    }

    override fun onStart() {
        val pinned = listOf(
            "system" to "font_scale" to "1.0",
            "global" to "window_animation_scale" to animations,
            "global" to "transition_animation_scale" to animations,
            "global" to "animator_duration_scale" to animations
        )
        pinned.forEach { (setting, value) ->
            before += setting to shell("settings get ${setting.first} ${setting.second}")
            shell("settings put ${setting.first} ${setting.second} $value")
        }
        // The new text size reaches the app a moment after the setting is written.
        val deadline = SystemClock.uptimeMillis() + 10_000
        while (targetContext.resources.configuration.fontScale != 1f) {
            check(SystemClock.uptimeMillis() < deadline) { "The test device did not take font scale 1.0" }
            SystemClock.sleep(100)
        }
        super.onStart()
    }

    override fun finish(resultCode: Int, results: Bundle?) {
        before.forEach { (setting, value) ->
            if (value == "null") shell("settings delete ${setting.first} ${setting.second}")
            else shell("settings put ${setting.first} ${setting.second} $value")
        }
        super.finish(resultCode, results)
    }

    /** Runs a shell command and returns what it printed, once it has finished. */
    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(uiAutomation.executeShellCommand(command))
            .bufferedReader().use { it.readText().trim() }
}
