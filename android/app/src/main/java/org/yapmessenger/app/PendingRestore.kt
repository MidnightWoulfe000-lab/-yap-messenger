package org.yapmessenger.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.nio.ByteBuffer
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The Easy backup Android handed back before first launch (spec 7, step 2). The backup agent never lets the platform
 * write the readable file into `filesDir`. It passes the bytes here, and they wait wrapped by a new Android Keystore
 * key, in the folder the backup rules leave out, until the person is asked "Restore this Yap?". Refusing deletes
 * them. An abandoned one is deleted after 14 days (spec 7, step 2, proposed).
 *
 * The bytes are the engine's own padded body. This class only wraps and unwraps them; it does not parse them.
 */
internal class PendingRestore(context: Context, private val clock: () -> Long = System::currentTimeMillis) {
    private val directory = File(context.noBackupFilesDir, "backup-pending")
    private val file = File(directory, "easy-restore.bin")

    fun exists() = file.isFile

    /** Keeps [body] wrapped by a new Keystore key, replacing any earlier pending restore. */
    fun save(body: ByteArray) {
        check(body.size in 1..LIMIT) { "Backup is too large" }
        delete()
        check(directory.isDirectory || directory.mkdirs()) { "Pending restore folder unavailable" }
        val created = clock()
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key(create = true))
        cipher.updateAAD(aad(created))
        val sealed = cipher.doFinal(body)
        val out = ByteBuffer.allocate(4 + 8 + cipher.iv.size + sealed.size)
            .put(MAGIC).putLong(created).put(cipher.iv).put(sealed).array()
        file.outputStream().use { it.write(out); it.fd.sync() }
    }

    /** The saved bytes, or null if none, or if it has expired or cannot be opened (then it is deleted). */
    fun load(): ByteArray? {
        if (!file.isFile) return null
        return try {
            val all = file.readBytes()
            check(all.size > 4 + 8 + 12 + 16 && all.copyOfRange(0, 4).contentEquals(MAGIC))
            val created = ByteBuffer.wrap(all, 4, 8).long
            if (expired(created, clock())) { delete(); return null }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key(create = false), GCMParameterSpec(128, all.copyOfRange(12, 24)))
            cipher.updateAAD(aad(created))
            cipher.doFinal(all, 24, all.size - 24)
        } catch (_: Exception) { delete(); null }
    }

    fun delete() {
        runCatching { if (file.isFile) file.outputStream().use { it.write(ByteArray(file.length().toInt().coerceAtMost(LIMIT))); it.fd.sync() } }
        file.delete()
        runCatching { KeyStore.getInstance("AndroidKeyStore").apply { load(null); deleteEntry(ALIAS) } }
    }

    private fun aad(created: Long) = ("Yap pending restore v1 $created").toByteArray(Charsets.UTF_8)

    private fun key(create: Boolean): SecretKey {
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keys.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        check(create) { "The key for the pending restore is missing" }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setRandomizedEncryptionRequired(true).build())
        }.generateKey()
    }

    companion object {
        private const val ALIAS = "org.yapmessenger.backup-pending-v1"
        private val MAGIC = "YPR1".toByteArray()
        private const val LIMIT = 2_097_152
        const val LIFE_MS = 14L * 24 * 60 * 60 * 1000
        fun expired(created: Long, now: Long) = now - created > LIFE_MS
    }
}
