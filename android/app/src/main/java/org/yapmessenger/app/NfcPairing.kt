package org.yapmessenger.app

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.nfc.NfcAdapter
import android.nfc.Tag
import android.nfc.cardemulation.HostApduService
import android.nfc.tech.IsoDep
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Nfc
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver

/**
 * Tap to pair. The phone showing a pairing code also answers as an NFC card (host card emulation) that
 * hands over exactly the same text as the QR code, and the phone on the Add a friend page reads it
 * with NFC reader mode. What is read goes through the same import as a scanned QR code: no new
 * payload and no new cryptography.
 *
 * The card protocol is two commands over ISO 7816-4:
 *  - SELECT by name with [AID], answered with 9000;
 *  - READ (CLA 80, INS B0, P1P2 = offset into the payload, Le = how many bytes) answered with that
 *    slice and 9000. A slice shorter than asked for (or empty) is the end.
 * Anything else is refused.
 */
internal object NfcPairing {
    /** F0 marks a proprietary AID. The rest spells "YAPPAIR" and a version byte. */
    val AID: ByteArray = byteArrayOf(0xF0.toByte(), 0x59, 0x41, 0x50, 0x50, 0x41, 0x49, 0x52, 0x01)
    const val AID_HEX = "F05941505041495201"

    /** The payload being offered right now, or null. Set only while a code panel is on screen. */
    @Volatile var serving: String? = null

    /** True when the screen is on and the phone is unlocked: the only time the card answers. */
    fun phoneIsOpen(context: Context): Boolean {
        val power = context.getSystemService(Context.POWER_SERVICE) as PowerManager
        val keys = context.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        return power.isInteractive && !keys.isKeyguardLocked
    }
}

internal enum class NfcState { None, Off, On }

internal fun nfcState(context: Context): NfcState {
    val adapter = NfcAdapter.getDefaultAdapter(context) ?: return NfcState.None
    return if (adapter.isEnabled) NfcState.On else NfcState.Off
}

/** The card side. Pure, so it can be tested without a phone. */
internal class PairingApdu(private val payload: () -> ByteArray?) {
    private var selected = false

    fun respond(command: ByteArray): ByteArray {
        if (command.size < 4) return SW_WRONG_LENGTH
        val cla = command[0].toInt() and 0xFF
        val ins = command[1].toInt() and 0xFF
        val p1 = command[2].toInt() and 0xFF
        val p2 = command[3].toInt() and 0xFF
        if (cla == 0x00 && ins == 0xA4) {
            if (p1 != 0x04 || p2 != 0x00 || command.size < 5) { selected = false; return SW_NOT_FOUND }
            val lc = command[4].toInt() and 0xFF
            val name = if (command.size >= 5 + lc) command.copyOfRange(5, 5 + lc) else ByteArray(0)
            selected = name.contentEquals(NfcPairing.AID) && payload() != null
            return if (selected) SW_OK else SW_NOT_FOUND
        }
        if (cla == 0x80 && ins == 0xB0) {
            val data = payload()
            if (!selected || data == null) return SW_NOT_ALLOWED
            val offset = (p1 shl 8) or p2
            if (offset > data.size) return SW_BAD_OFFSET
            val le = if (command.size >= 5) (command[4].toInt() and 0xFF).let { if (it == 0) 256 else it } else 256
            val end = minOf(data.size, offset + minOf(le, MAX_SLICE))
            return data.copyOfRange(offset, end) + SW_OK
        }
        return if (cla != 0x00 && cla != 0x80) SW_BAD_CLASS else SW_BAD_INS
    }

    fun reset() { selected = false }

    companion object {
        const val MAX_SLICE = 240
        val SW_OK = byteArrayOf(0x90.toByte(), 0x00)
        val SW_NOT_FOUND = byteArrayOf(0x6A, 0x82.toByte())
        val SW_NOT_ALLOWED = byteArrayOf(0x69, 0x85.toByte())
        val SW_BAD_OFFSET = byteArrayOf(0x6B, 0x00)
        val SW_WRONG_LENGTH = byteArrayOf(0x67, 0x00)
        val SW_BAD_INS = byteArrayOf(0x6D, 0x00)
        val SW_BAD_CLASS = byteArrayOf(0x6E, 0x00)
    }
}

/** What a tap produced. */
internal sealed interface NfcRead {
    /** The other phone's code, exactly the text its QR code shows. */
    data class Got(val text: String) : NfcRead
    /** Something answered, but it is not a Yap phone showing a code. */
    data object WrongPhone : NfcRead
    /** The phones moved apart before the whole code had been read. */
    data object PulledApart : NfcRead
}

/** Reader side: select the card, then read the payload in slices. */
internal fun readPairingResult(transceive: (ByteArray) -> ByteArray): NfcRead {
    try {
        val select = byteArrayOf(0x00, 0xA4.toByte(), 0x04, 0x00, NfcPairing.AID.size.toByte()) + NfcPairing.AID + byteArrayOf(0x00)
        if (!endsOk(transceive(select))) return NfcRead.WrongPhone
        val out = java.io.ByteArrayOutputStream()
        while (out.size() <= MAX_PAYLOAD) {
            val at = out.size()
            val read = byteArrayOf(0x80.toByte(), 0xB0.toByte(), (at shr 8).toByte(), at.toByte(), PairingApdu.MAX_SLICE.toByte())
            val reply = transceive(read)
            if (!endsOk(reply)) return NfcRead.WrongPhone
            val slice = reply.copyOfRange(0, reply.size - 2)
            out.write(slice)
            if (slice.size < PairingApdu.MAX_SLICE) return if (out.size() == 0) NfcRead.WrongPhone else NfcRead.Got(out.toString(Charsets.UTF_8.name()))
        }
        return NfcRead.WrongPhone
    } catch (e: java.io.IOException) {
        return NfcRead.PulledApart
    }
}

/** The same read, for callers that only want the text. */
internal fun readPairingPayload(transceive: (ByteArray) -> ByteArray): String? = (readPairingResult(transceive) as? NfcRead.Got)?.text

private const val MAX_PAYLOAD = 8 * 1024
private fun endsOk(reply: ByteArray) = reply.size >= 2 && reply[reply.size - 2] == 0x90.toByte() && reply[reply.size - 1] == 0.toByte()

/** The system's card service. Answers only while a code panel is open and the phone is awake and unlocked. */
class YapNfcService : HostApduService() {
    private val apdu = PairingApdu { if (NfcPairing.phoneIsOpen(this)) NfcPairing.serving?.toByteArray(Charsets.UTF_8) else null }

    override fun processCommandApdu(commandApdu: ByteArray?, extras: Bundle?): ByteArray =
        apdu.respond(commandApdu ?: ByteArray(0))

    override fun onDeactivated(reason: Int) { apdu.reset() }
}

/**
 * Keeps NFC working for as long as it is on screen. [serve] is the code's text to answer as a card with;
 * [reading] says this phone should also read another phone, with the outcome of each tap going to [onResult].
 * Both stop when this leaves the screen or the app is paused.
 *
 * A phone cannot be a card while it is reading, so when it must do both (two friends pairing) it takes
 * turns in short, uneven windows. Two phones doing that find each other within a second or two.
 */
@Composable
internal fun NfcPairingSession(serve: String?, reading: Boolean = false, onResult: ((NfcRead) -> Unit)? = null) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val result by rememberUpdatedState(onResult)
    val text by rememberUpdatedState(serve)
    val wantRead = reading && onResult != null
    var resumed by remember { mutableStateOf(false) }
    DisposableEffect(owner) {
        val watcher = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) resumed = true else if (event == Lifecycle.Event.ON_PAUSE) resumed = false
        }
        owner.lifecycle.addObserver(watcher)
        resumed = owner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        onDispose { owner.lifecycle.removeObserver(watcher); resumed = false }
    }
    // Answer as a card whenever there is something to offer.
    DisposableEffect(resumed, serve != null) {
        if (resumed && text != null) NfcPairing.serving = text
        onDispose { NfcPairing.serving = null }
    }
    // Read, taking turns with the card side when both are wanted.
    val taking = wantRead && serve != null
    var readerOn by remember { mutableStateOf(true) }
    androidx.compose.runtime.LaunchedEffect(resumed, taking) {
        readerOn = true
        if (resumed && taking) while (true) {
            kotlinx.coroutines.delay((700..1500).random().toLong())
            readerOn = !readerOn
        }
    }
    DisposableEffect(resumed, wantRead, readerOn) {
        val activity = context as? Activity
        val adapter = NfcAdapter.getDefaultAdapter(context)
        if (resumed && wantRead && readerOn && activity != null && adapter != null && adapter.isEnabled) {
            adapter.enableReaderMode(activity, { tag: Tag ->
                val outcome = IsoDep.get(tag)?.let { iso ->
                    try {
                        iso.connect(); iso.timeout = 3000
                        readPairingResult { iso.transceive(it) }
                    } catch (e: java.io.IOException) {
                        NfcRead.PulledApart
                    } finally { runCatching { iso.close() } }
                } ?: NfcRead.WrongPhone
                activity.runOnUiThread { result?.invoke(outcome) }
            }, NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_NFC_B or NfcAdapter.FLAG_READER_SKIP_NDEF_CHECK, null)
        }
        onDispose { if (activity != null && adapter != null) runCatching { adapter.disableReaderMode(activity) } }
    }
}

/** The state of NFC on this phone, refreshed whenever the app comes back to the front. */
@Composable
internal fun rememberNfcState(): NfcState {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    var state by remember { mutableStateOf(nfcState(context)) }
    DisposableEffect(owner) {
        val watcher = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_RESUME) state = nfcState(context) }
        owner.lifecycle.addObserver(watcher)
        onDispose { owner.lifecycle.removeObserver(watcher) }
    }
    return state
}

/** Nothing without NFC; a way to turn it on when it is off; and the instruction when it is ready. */
@Composable
internal fun NfcHint(state: NfcState, openNfcSettings: () -> Unit, modifier: Modifier = Modifier) {
    when (state) {
        NfcState.None -> Unit
        NfcState.On -> Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
            Icon(Icons.Outlined.Nfc, null, tint = Lime, modifier = Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
            Text("Hold phones back to back", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodySmall)
        }
        NfcState.Off -> Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
            Text("Turn on NFC to tap phones", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodySmall)
            TextButton(onClick = openNfcSettings) { Text("NFC settings", color = Lime) }
        }
    }
}

internal fun openNfcSettings(context: Context) {
    runCatching { context.startActivity(Intent(Settings.ACTION_NFC_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}
