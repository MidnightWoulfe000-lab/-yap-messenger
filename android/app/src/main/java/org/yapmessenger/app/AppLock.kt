package org.yapmessenger.app

import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.view.WindowManager
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Fingerprint
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity

/** The app comes back to the lock screen after being away for longer than this. */
internal const val AppLockGraceMs = 60_000L

/**
 * An optional lock screen. It does not change how anything is stored: messages stay encrypted
 * on the phone either way. It asks for a fingerprint, face or the phone's PIN, pattern or password
 * to open the app. The on/off choice is kept in the app's ordinary preferences.
 */
internal class AppLock(private val activity: FragmentActivity) {
    private val prefs = activity.getSharedPreferences("yap_profile", Context.MODE_PRIVATE)
    var enabled by mutableStateOf(prefs.getBoolean(KEY, false)); private set
    var locked by mutableStateOf(enabled); private set
    /** Why the last check did not pass, for the lock screen and the settings page. */
    var message by mutableStateOf(""); private set
    private var leftAt = 0L
    private var prompting = false

    init { applyScreenshotBlock() }

    /** The strongest check this phone can do: fingerprint or face (strong), or the screen lock. */
    private fun authenticators(): Int =
        if (Build.VERSION.SDK_INT >= 30) BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL
        else BiometricManager.Authenticators.BIOMETRIC_WEAK or BiometricManager.Authenticators.DEVICE_CREDENTIAL

    /** Null when the lock can be used; otherwise the reason it cannot. */
    fun unavailableReason(): String? = lockUnavailableReason(BiometricManager.from(activity).canAuthenticate(authenticators()))

    fun turn(on: Boolean) {
        if (on == enabled) return
        if (!on) { store(false); return }
        // Turning it on needs a pass first, so the person knows the check works on this phone.
        authenticate("Turn on app lock") { store(true); locked = false }
    }

    private fun store(value: Boolean) {
        prefs.edit().putBoolean(KEY, value).apply()
        enabled = value
        if (!value) locked = false
        message = ""
        applyScreenshotBlock()
    }

    /** The screen cannot be captured, and the recent-apps card is blank, while the lock is on. */
    private fun applyScreenshotBlock() {
        if (enabled) activity.window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    fun onStop() { leftAt = SystemClock.elapsedRealtime() }

    fun onStart() {
        if (enabled && leftAt != 0L && SystemClock.elapsedRealtime() - leftAt > AppLockGraceMs) locked = true
    }

    fun unlock() = authenticate("Unlock Yap") { locked = false }

    /** Asks for the lock again before a sensitive step when the app lock is on; goes straight on when it is off (profile backup, spec 6.4). */
    fun confirm(title: String, then: () -> Unit) { if (!enabled) then() else authenticate(title, then) }

    private fun authenticate(title: String, onSuccess: () -> Unit) {
        if (prompting) return
        unavailableReason()?.let { message = it; return }
        prompting = true
        val prompt = BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) { prompting = false; message = ""; onSuccess() }
            override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                prompting = false
                // The person backing out is not an error worth shouting about.
                message = if (errorCode == BiometricPrompt.ERROR_USER_CANCELED || errorCode == BiometricPrompt.ERROR_CANCELED) "" else errString.toString()
            }
        })
        prompt.authenticate(BiometricPrompt.PromptInfo.Builder().setTitle(title).setAllowedAuthenticators(authenticators()).build())
    }

    private companion object { const val KEY = "app_lock" }
}

/** Why the lock cannot be used, from `BiometricManager.canAuthenticate`; null when it can. */
internal fun lockUnavailableReason(status: Int): String? = when (status) {
    BiometricManager.BIOMETRIC_SUCCESS -> null
    BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED, BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE ->
        "Set up a fingerprint, face or screen lock (PIN, pattern or password) in your phone's settings first."
    BiometricManager.BIOMETRIC_ERROR_HW_UNAVAILABLE -> "The phone's fingerprint or face check is not available right now. Try again in a moment."
    else -> "This phone cannot check a fingerprint, face or screen lock for Yap."
}

internal const val AppLockExplanation =
    "Asks for your fingerprint, face or phone PIN to open Yap. Your messages are already encrypted on the phone; this stops someone using the app on your unlocked phone."

/** Shown instead of the app while it is locked. Shows nothing from any chat. */
@Composable
internal fun LockScreen(message: String, unlock: () -> Unit) {
    Column(
        Modifier.fillMaxSize().background(YapSheetPalette.StageInk).safeDrawingPadding().padding(28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center
    ) {
        Image(painterResource(R.drawable.yap_logo), contentDescription = "Yap", modifier = Modifier.widthIn(max = 200.dp).fillMaxWidth())
        Spacer(Modifier.height(28.dp))
        Box(
            modifier = Modifier
                .size(72.dp)
                .clip(CircleShape)
                .background(YapSheetPalette.StageCard)
                .border(1.dp, Lime.copy(alpha = 0.45f), CircleShape),
            contentAlignment = Alignment.Center
        ) {
            Icon(Icons.Outlined.Lock, contentDescription = null, tint = Lime, modifier = Modifier.size(30.dp))
        }
        Spacer(Modifier.height(18.dp))
        Text("Yap is locked", color = YapSheetPalette.StageText, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(6.dp))
        Text(
            "Messages are encrypted on this phone.",
            color = YapSheetPalette.StageMuted,
            style = MaterialTheme.typography.bodyMedium,
            textAlign = TextAlign.Center
        )
        if (message.isNotEmpty()) {
            Spacer(Modifier.height(16.dp))
            Text(
                message,
                color = Coral,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }
            )
        }
        Spacer(Modifier.height(28.dp))
        YapSheetPrimaryButton(label = "Unlock", onClick = unlock, icon = Icons.Outlined.Fingerprint)
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun LockScreenPreview() {
    YapTheme {
        LockScreen(message = "", unlock = {})
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun LockScreenErrorPreview() {
    YapTheme {
        LockScreen(
            message = "The phone's fingerprint or face check is not available right now. Try again in a moment.",
            unlock = {}
        )
    }
}
