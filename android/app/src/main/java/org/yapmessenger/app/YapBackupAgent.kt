package org.yapmessenger.app

import android.app.Application
import android.app.backup.BackupAgent
import android.app.backup.BackupDataInput
import android.app.backup.BackupDataOutput
import android.app.backup.FullBackupDataOutput
import android.os.Build
import android.os.ParcelFileDescriptor
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream

/**
 * Yap's part of Android's backup (profile backup spec, sections 5.1, 6.2 and 7).
 *
 * Only full backups are used. The XML rules name the two backup files and nothing else. This class adds the two decisions the XML
 * cannot make:
 *
 * * **Easy** (readable body, locked by Android's client-side encryption): the body is made only when the run is on Android 12 or later,
 *   advertises client-side encryption and is not a phone-to-phone transfer ([BackupAdmission.easyRun]). It exists only inside this
 *   call and is deleted before it returns, and again by the start-up sweep if the process was killed. It is made for every call, because a
 *   measurement call cannot be told from a real run.
 * * **Restore**: the platform's default would write the readable Easy file into `filesDir`. This agent takes the bytes itself, and keeps
 *   them wrapped by a new Keystore key ([PendingRestore]). The model offers them only if the store is still empty when Yap opens, and deletes them otherwise. The sealed Strict file is let
 *   through to `filesDir/backup`, where it is safe to leave.
 *
 * Nothing here seals, derives or stores a key. The engine does the sealing.
 */
class YapBackupAgent : BackupAgent() {
    override fun onCreate() {
        super.onCreate()
        // The first thing the process does for Android's backup: a readable copy left by an earlier cut-short run goes.
        runCatching { BackupFiles(filesDir).sweep() }
    }

    // Key-value backup is not used (the manifest says full backup only).
    override fun onBackup(oldState: ParcelFileDescriptor?, data: BackupDataOutput?, newState: ParcelFileDescriptor?) {}
    override fun onRestore(data: BackupDataInput?, appVersionCode: Int, newState: ParcelFileDescriptor?) {}

    override fun onFullBackup(data: FullBackupDataOutput) {
        val files = BackupFiles(filesDir)
        val prefs = BackupPrefs(this)
        val flags = if (Build.VERSION.SDK_INT >= 28) data.transportFlags else 0
        try {
            // The model is only touched when a mode is on: with Off, a backup run must not open (or create) anything.
            when (prefs.mode) {
                BackupMode.Strict -> SecureModel.get(applicationContext as Application).refreshSealedBlocking() // best effort: an older sealed file is kept if this fails
                BackupMode.Easy -> if (BackupAdmission.easyRun(Build.VERSION.SDK_INT, flags)) {
                    SecureModel.get(applicationContext as Application).exportEasyBlocking()?.let { files.writeEasy(it); prefs.lastHandedToAndroid = System.currentTimeMillis() }
                }
                BackupMode.Off -> {}
            }
            // The XML rules pick the files; with Off, or a run that is not admitted, there is nothing of Yap's to pick.
            super.onFullBackup(data)
        } finally {
            files.deleteEasy()
        }
    }

    override fun onRestoreFile(data: ParcelFileDescriptor, size: Long, destination: File?, type: Int, mode: Long, mtime: Long) {
        if (destination?.name != BackupFiles.EASY_NAME) {
            // The sealed file: default handling puts it at filesDir/backup, where it is safe to leave.
            super.onRestoreFile(data, size, destination, type, mode, mtime)
            return
        }
        // The readable Easy file is never written. The bytes are read from the pipe and kept wrapped; the model decides at open whether the store is empty.
        val bytes = if (size in 1..LIMIT) readExactly(data, size.toInt()) else { drain(data, size); null }
        if (bytes != null && bodyIsABackup(bytes)) runCatching { PendingRestore(this).save(bytes) }
    }

    /** The engine reads it strictly without applying anything, so only a real backup body is ever kept. */
    private fun bodyIsABackup(bytes: ByteArray): Boolean = runCatching {
        val body = android.util.Base64.encodeToString(bytes, android.util.Base64.URL_SAFE or android.util.Base64.NO_PADDING or android.util.Base64.NO_WRAP)
        val request = JSONObject().put("op", "backup_inspect").put("args", JSONObject().put("body", body))
        JSONObject(NativeBridge.execute(request.toString(), System.currentTimeMillis())).optBoolean("ok")
    }.getOrDefault(false)

    private fun readExactly(pfd: ParcelFileDescriptor, size: Int): ByteArray? {
        val out = ByteArray(size)
        FileInputStream(pfd.fileDescriptor).let { input ->
            var read = 0
            while (read < size) { val n = input.read(out, read, size - read); if (n < 0) return null; read += n }
        }
        return out
    }
    private fun drain(pfd: ParcelFileDescriptor, size: Long) {
        val input = FileInputStream(pfd.fileDescriptor); val buffer = ByteArray(8192); var left = size
        while (left > 0) { val n = input.read(buffer, 0, minOf(buffer.size.toLong(), left).toInt()); if (n < 0) break; left -= n }
    }

    private companion object { const val LIMIT = 2_200_000L }
}
