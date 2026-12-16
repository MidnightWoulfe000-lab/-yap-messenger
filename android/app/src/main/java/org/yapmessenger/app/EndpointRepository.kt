package org.yapmessenger.app

import android.content.Context
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The 256-bit keys of the encrypted databases. A key is random, is kept only wrapped by an
 * Android Keystore key, and is handed to native code as 64 hex characters. A missing key for
 * an existing database fails closed: nothing is reset automatically.
 */
internal interface DatabaseKeys {
    fun key(name: String, create: Boolean): String
}

/** The endpoint refused an operation; nothing was stored and the identity stays open. */
internal class Refusal(message: String) : IllegalStateException(message)
/** The store or native layer failed; the identity is closed until it is opened again. */
internal class StoreFailure(message: String) : IllegalStateException(message)

internal class KeystoreDatabaseKeys(context: Context) : DatabaseKeys {
    private val directory = File(context.noBackupFilesDir, "messaging").apply { check(isDirectory || mkdirs()) }
    private val alias = "org.yapmessenger.database-keys-v2"
    private fun wrapping(create: Boolean): SecretKey {
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keys.getKey(alias, null) as? SecretKey)?.let { return it }
        check(create) { "The saved database key is missing. Restore is not supported; do not reset automatically." }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setRandomizedEncryptionRequired(true).build())
        }.generateKey()
    }
    private fun aad(name: String) = "Yap database key v2 $name".toByteArray(Charsets.UTF_8)
    override fun key(name: String, create: Boolean): String {
        val file = AtomicFile(File(directory, "$name.key"))
        if (file.baseFile.exists() || File(file.baseFile.path + ".bak").exists()) {
            val bytes = file.openRead().use { it.readBytesLimited(256) }
            check(bytes.size == 4 + 12 + 32 + 16 && bytes.copyOfRange(0, 4).contentEquals("YKK2".toByteArray())) { "Unknown database key format" }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, wrapping(false), GCMParameterSpec(128, bytes.copyOfRange(4, 16)))
            cipher.updateAAD(aad(name))
            return cipher.doFinal(bytes.copyOfRange(16, bytes.size)).toHex()
        }
        check(create) { "The saved database key is missing. Restore is not supported; do not reset automatically." }
        val fresh = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, wrapping(true))
        cipher.updateAAD(aad(name))
        val bytes = "YKK2".toByteArray() + cipher.iv + cipher.doFinal(fresh)
        var output: java.io.FileOutputStream? = null
        try {
            output = file.startWrite()
            output.write(bytes)
            output.fd.sync()
            file.finishWrite(output)
            output = null
            check(file.baseFile.inputStream().use { it.readBytesLimited(bytes.size + 1) }.contentEquals(bytes)) { "Database key could not be verified" }
        } catch (error: Exception) {
            output?.let(file::failWrite)
            throw error
        }
        return fresh.toHex()
    }
    private fun ByteArray.toHex() = joinToString("") { "%02x".format(it) }
}

internal fun java.io.InputStream.readBytesLimited(limit: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(4096)
    while (true) {
        val count = read(buffer)
        if (count < 0) break
        check(out.size() + count <= limit) { "Input exceeds storage limit" }
        out.write(buffer, 0, count)
    }
    return out.toByteArray()
}

/**
 * The host side of the encrypted endpoint database, which native code owns. Requests are small;
 * every result is committed in the database before it is returned. Caller owns one serial worker.
 * If the database or its key cannot be opened the repository stays locked and resets nothing.
 */
internal class EndpointRepository(
    private val directory: File,
    private val keys: DatabaseKeys,
    private val name: String = "endpoint-v2",
    private val wall: () -> Long = System::currentTimeMillis,
) {
    private val startedWall = wall()
    private val startedElapsed = SystemClock.elapsedRealtime()
    private var effective = startedWall
    private var lastElapsed = startedElapsed
    private var settings = JSONObject()
    private val database get() = File(directory, "$name.db")
    private var carrierKey: String? = null
    private var handle = 0L
    var locked = true
        private set
    private fun now(): Long {
        val elapsed = SystemClock.elapsedRealtime()
        effective = maxOf(effective + (elapsed - lastElapsed).coerceAtLeast(0), wall(), startedWall + elapsed - startedElapsed)
        lastElapsed = elapsed
        return effective
    }
    private fun native(operation: String, args: JSONObject = JSONObject()): JSONObject {
        val request = JSONObject().put("op", operation).put("args", args)
        if (handle != 0L) request.put("endpoint", handle)
        val result = JSONObject(NativeBridge.execute(request.toString(), now()))
        if (!result.optBoolean("ok")) {
            val reason = result.optString("error", "Native operation rejected")
            // Only a failure of the store itself (or an unclassified native failure) locks the identity.
            // A refusal by the endpoint left the stored state as it was.
            throw if (result.optBoolean("storage", true)) StoreFailure(reason) else Refusal(reason)
        }
        return result
    }
    private fun openHandle(key: String): Long =
        native("endpoint_open", JSONObject().put("path", database.absolutePath).put("key", key)).getLong("handle")
    fun open(): JSONObject { openStore(); return initialise() }
    /**
     * Opens the database without making an identity, and says whether it holds none yet. The first-run restore
     * question (profile backup, spec 7) is asked between this and [initialise] or [restore]; the repository stays locked until then.
     */
    fun openStore(): Boolean {
        locked = true
        check(directory.isDirectory || directory.mkdirs()) { "Storage directory unavailable" }
        val existing = database.exists()
        // Yap is unreleased: state from the old snapshot format is deleted, never migrated.
        if (!existing) removeOldState()
        val key = keys.key(name, create = !existing)
        close()
        endpointKey = key
        // The v2 spray-and-wait carrier file is not read any more.
        directory.listFiles()?.filter { it.name.startsWith("relay-v2.db") }?.forEach { it.delete() }
        handle = try { openHandle(key) } catch (failure: StoreFailure) {
            // A database whose creation was cut short (a restore by Android kills the app's processes, and the first-run question can be left
            // open) has no table for attachment recovery. A complete database always has one, so this one never held an identity.
            // It and its empty attachment folder are deleted and made again. Nothing else is ever deleted here.
            if (failure.message.orEmpty().contains("no such table: file_delete_intents")) {
                listOf("", "-wal", "-shm").forEach { File(database.path + it).delete() }
                File(directory, "$name.attachments").deleteRecursively()
                openHandle(key)
            } else throw failure
        }
        settings = native("settings_get").getJSONObject("data").getJSONObject("settings")
        // A database made just now holds no identity. An older one is asked, without changing anything.
        if (!existing) return true
        return try { native("view"); false } catch (refused: Refusal) {
            if (refused.message.orEmpty().startsWith("endpoint state missing")) true else throw refused
        }
    }
    /** Makes a new identity (or shows the one stored) and unlocks. */
    fun initialise(): JSONObject {
        val result = native("init")
        locked = false
        return result
    }
    /**
     * Restores a backup into the empty store: `{"body"}` (Easy) or `{"container", "code"}` (Strict). The engine commits once
     * and queues the notices in the same transaction. A refusal leaves the store empty and the question open.
     */
    fun restore(arguments: JSONObject): JSONObject {
        check(locked && handle != 0L) { "The restore must be the first thing done with an empty store" }
        val result = native("backup_restore", arguments)
        locked = false
        return result
    }
    /** Backup operations that need no stored state: a new recovery code, the code check, and a preview of a backup. */
    fun stateless(operation: String, arguments: JSONObject): JSONObject = native(operation, arguments)
    /** Closes the database, which folds its log into the file. A later open starts again. */
    fun close() {
        locked = true
        if (handle != 0L) { runCatching { native("endpoint_close") }; handle = 0 }
    }
    private fun removeOldState() {
        // The first encrypted snapshot format and the first carrier database.
        directory.listFiles()?.filter { it.name.startsWith("endpoint-v1") || it.name.startsWith("relay-v1") }?.forEach { it.delete() }
        runCatching { KeyStore.getInstance("AndroidKeyStore").apply { load(null); deleteEntry("org.yapmessenger.endpoint-v1") } }
    }
    fun call(operation: String, arguments: JSONObject = JSONObject()): JSONObject {
        check(!locked) { "Identity storage is locked. Retry opening it before sending." }
        return try { native(operation, arguments) } catch (error: Exception) { if (error !is Refusal) locked = true; throw error }
    }
    fun settings(): JSONObject = JSONObject(settings.toString())
    fun saveSettings(value: JSONObject) {
        check(!locked)
        try { native("settings_set", JSONObject().put("settings", value)) } catch (error: Exception) { if (error !is Refusal) locked = true; throw error }
        settings = JSONObject(value.toString())
    }
    private var endpointKey: String? = null
    /** Nearby carrier operations (mesh v3.1): native owns the carrier and the outbox rules. */
    fun mesh(operation: String, arguments: JSONObject = JSONObject()): JSONObject {
        check(!locked)
        val key = carrierKey ?: keys.key("relay-v2", create = true).also { carrierKey = it }
        val own = endpointKey ?: keys.key(name, create = false).also { endpointKey = it }
        val result = native(operation, arguments.put("path", File(directory, "carrier-v3.db").absolutePath).put("db_key", key)
            .put("endpoint_path", database.absolutePath).put("endpoint_key", own))
        return result.optJSONObject("data") ?: JSONObject()
    }
    /** Carrier (relay) operations. The carrier database has its own key. */
    fun relay(operation: String, arguments: JSONObject): JSONObject {
        check(!locked)
        val key = carrierKey ?: keys.key("relay-v2", create = true).also { carrierKey = it }
        val result = native(operation, arguments.put("db_key", key))
        return result.optJSONObject("data") ?: JSONObject()
    }
}
