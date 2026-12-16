package org.yapmessenger.app

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.SecureRandom

/*
 * Profile backup, Android side (stage 4 of docs/proposals/profile-backup-spec-v1.md, version 1.6).
 * Everything here is plain logic that can be tested without a phone: the three modes, the two files,
 * the rule for when Android's encrypted backup may be given the readable copy, the recovery-code
 * check the screen asks for, and the translation of chat settings to and from the engine's shapes.
 * The cryptography is the engine's (Rust); nothing here seals, derives or stores a key.
 */

/** The three choices of the setup question (spec 6.1). */
internal enum class BackupMode(val key: String) {
    Off("off"), Easy("easy"), Strict("strict");
    companion object { fun of(key: String?) = entries.firstOrNull { it.key == key } ?: Off }
}

/** The two backup files, in one folder inside `filesDir` (spec 6.1). Only one of them exists at a time. */
internal class BackupFiles(filesDir: File) {
    val directory = File(filesDir, "backup")
    val easy = File(directory, EASY_NAME)
    val strict = File(directory, STRICT_NAME)

    /** Writes the sealed container next to its final name and swaps it in, so a crash never leaves half a file. */
    fun writeStrict(bytes: ByteArray) {
        check(directory.isDirectory || directory.mkdirs()) { "Backup folder unavailable" }
        val temp = File(directory, "$STRICT_NAME.tmp")
        temp.outputStream().use { it.write(bytes); it.fd.sync() }
        check(temp.renameTo(strict) || (strict.delete() && temp.renameTo(strict))) { "Backup file could not be saved" }
    }

    /** Writes the readable Easy copy. Only the backup agent calls this, and removes it before it returns. */
    fun writeEasy(bytes: ByteArray) {
        check(directory.isDirectory || directory.mkdirs()) { "Backup folder unavailable" }
        easy.outputStream().use { it.write(bytes); it.fd.sync() }
    }

    fun easyExists() = easy.exists()
    fun strictExists() = strict.exists()
    fun strictBytes(): ByteArray? = strict.takeIf { it.isFile && it.length() in 1..STRICT_LIMIT }?.readBytes()

    /** Overwrites then deletes, best effort: flash storage may keep earlier copies (spec 6.2, item 3). */
    fun wipe(file: File) {
        runCatching { if (file.isFile) file.outputStream().use { out -> out.write(ByteArray(file.length().toInt().coerceAtMost(STRICT_LIMIT))); out.fd.sync() } }
        file.delete()
    }
    fun deleteEasy() = wipe(easy)
    fun deleteStrict() { wipe(strict); File(directory, "$STRICT_NAME.tmp").delete() }
    /** Off deletes both (spec 6.1). */
    fun deleteBoth() { deleteEasy(); deleteStrict() }

    /** The start-up sweep (spec 6.2, item 2): a readable copy left by a killed backup goes the next time Yap runs. Returns whether one was found. */
    fun sweep(): Boolean { val found = easy.exists(); if (found) deleteEasy(); return found }

    companion object {
        const val EASY_NAME = "yap-profile-backup-v1.ybk"
        const val STRICT_NAME = "yap-profile-backup-v1.ybs"
        /** The body cap is 2 MiB (engine `BODY_MAX`); a sealed container is a little larger. */
        const val STRICT_LIMIT = 2_200_000
    }
}

/** The rules of spec 5.1 for Easy. They are pure so the cases can be tested without the platform. */
internal object BackupAdmission {
    const val FLAG_CLIENT_SIDE_ENCRYPTION = 1   // BackupAgent.FLAG_CLIENT_SIDE_ENCRYPTION_ENABLED
    const val FLAG_DEVICE_TO_DEVICE = 2         // BackupAgent.FLAG_DEVICE_TO_DEVICE_TRANSFER

    /** Easy is offered only on Android 12 and later, as a product choice (rule 1). */
    fun easyOffered(sdk: Int) = sdk >= 31

    /**
     * Whether this run of Android's full backup may be handed the readable Easy copy (rule 2): Android 12 or later,
     * the run says client-side encryption is available, and it is not a phone-to-phone transfer.
     * The flags only say the run advertises encryption. They cannot show that an upload finished (rule 3).
     */
    fun easyRun(sdk: Int, transportFlags: Int) =
        easyOffered(sdk) && transportFlags and FLAG_CLIENT_SIDE_ENCRYPTION != 0 && transportFlags and FLAG_DEVICE_TO_DEVICE == 0
}

/** What the person has chosen, and what Yap did last. Plain preferences, which the backup rules leave out. */
internal class BackupPrefs(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("yap_backup", Context.MODE_PRIVATE)
    var mode: BackupMode
        get() = BackupMode.of(prefs.getString("mode", null))
        set(value) { prefs.edit().putString("mode", value.key).apply() }
    /** When Yap last handed a file to Android, or wrote the sealed file (never "backed up"). */
    var lastWritten: Long
        get() = prefs.getLong("last_written", 0)
        set(value) { prefs.edit().putLong("last_written", value).apply() }
    /** The last time Android's backup asked Yap for a file and Yap handed one over. */
    var lastHandedToAndroid: Long
        get() = prefs.getLong("last_handed", 0)
        set(value) { prefs.edit().putLong("last_handed", value).apply() }
    var lastProblem: String
        get() = prefs.getString("last_problem", "").orEmpty()
        set(value) { prefs.edit().putString("last_problem", value).apply() }
    /** A group return just finished: ask once for a fresh backup (spec 17, stage 4 product item). */
    var freshBackupPrompt: Boolean
        get() = prefs.getBoolean("fresh_prompt", false)
        set(value) { prefs.edit().putBoolean("fresh_prompt", value).apply() }
    /** The identity this phone restored from a backup: the setting starts Off and says so once. */
    var restoredNote: Boolean
        get() = prefs.getBoolean("restored_note", false)
        set(value) { prefs.edit().putBoolean("restored_note", value).apply() }
}

/** The recovery code as the person is shown it: 16 groups of four, and the check of spec 5.2 that asks for two of them back. */
internal object RecoveryQuiz {
    fun groups(code: String): List<String> = code.trim().split('-').filter { it.isNotEmpty() }

    /** Two different group numbers (1 to 16), lowest first, chosen by [random]. */
    fun pick(random: SecureRandom = SecureRandom(), count: Int = 16): List<Int> {
        val first = random.nextInt(count)
        var second = random.nextInt(count - 1)
        if (second >= first) second++
        return listOf(first, second).sorted().map { it + 1 }
    }

    /** True when each typed group matches the group the code has at that number, ignoring case and stray spaces. */
    fun matches(code: String, numbers: List<Int>, typed: List<String>): Boolean {
        val all = groups(code)
        if (numbers.size != typed.size || numbers.isEmpty()) return false
        return numbers.indices.all { i ->
            val want = all.getOrNull(numbers[i] - 1) ?: return false
            normalise(typed[i]) == want
        }
    }

    private fun normalise(text: String) = text.trim().uppercase().replace(" ", "").replace('O', '0').replace('I', '1').replace('L', '1')
}

/** The refusal text for a wrong code or a damaged file: one answer for both (spec 5.3). */
internal const val BackupWrongCode = "That code does not open this backup."

/** Short, honest words for the screens. Nothing here promises a cloud copy exists (spec 2, rule 5). */
internal object BackupWords {
    fun handed(at: Long, now: Long = System.currentTimeMillis()): String =
        if (at <= 0) "Yap has not handed a file to Android yet" else "Yap handed a file to Android ${ago(at, now)}"
    fun written(at: Long, now: Long = System.currentTimeMillis()): String =
        if (at <= 0) "Yap has not saved the sealed file yet" else "Yap saved the sealed file ${ago(at, now)}"

    fun ago(at: Long, now: Long): String {
        val minutes = ((now - at) / 60_000).coerceAtLeast(0)
        return when {
            minutes < 1 -> "just now"
            minutes < 60 -> "$minutes minute${if (minutes == 1L) "" else "s"} ago"
            minutes < 60 * 24 -> "${minutes / 60} hour${if (minutes / 60 == 1L) "" else "s"} ago"
            else -> "${minutes / (60 * 24)} day${if (minutes / (60 * 24) == 1L) "" else "s"} ago"
        }
    }

    const val MOVED_TITLE = "Yap is now on another phone"
    const val MOVED_BODY = "This phone is no longer this person's Yap. Nothing can be sent or read here any more."

    /** The chat-list line for a friend that was restored from a backup and has not reconnected yet. */
    fun friendLine(needsScan: Boolean) = if (needsScan) "Scan to reconnect" else "Waiting to reconnect"

    /** The chat-list line for a group being rejoined, from the engine's `status`. */
    fun groupLine(status: String) = when (status) {
        "may_have_changed" -> "This group may have changed. Ask a member."
        "in_person" -> "Ask a member to add you back, in person."
        else -> "Waiting for members"
    }
}

/** What a restored backup holds, for the "Restore Ravi's Yap?" question. Read from the engine without applying anything. */
internal data class BackupPreview(val friends: Int, val groups: Int, val createdAt: Long, val counter: Long)

/** One restore candidate found on this phone. */
internal enum class RestoreSource { Easy, Strict }

/** Everything the first-run restore screen needs. */
internal data class RestoreOffer(val easy: BackupPreview?, val strictFile: Boolean)

/** Chat settings, translated to and from the engine's backup shapes (spec 3.1 and the `backup_export` contract). */
internal object BackupSettingsCodec {
    private fun ref(chat: String): JSONObject? = when {
        chat.startsWith("secure:") -> JSONObject().put("kind", "friend").put("id", chat.removePrefix("secure:"))
        chat.startsWith("group:") -> JSONObject().put("kind", "group").put("id", chat.removePrefix("group:"))
        else -> null
    }
    private fun refs(chats: Collection<String>) = JSONArray().apply { chats.mapNotNull(::ref).forEach { put(it) } }
    private fun chatOf(ref: JSONObject): String? {
        val id = ref.optString("id").ifEmpty { return null }
        return when (ref.optString("kind")) { "friend" -> "secure:$id"; "group" -> "group:$id"; else -> null }
    }

    /** The `settings` argument of `backup_export`. Mutes that have already ended are left out. */
    fun export(prefs: ChatPrefs, now: Long = System.currentTimeMillis()): JSONObject {
        val mutes = JSONArray()
        prefs.mutedUntil().forEach { (chat, until) ->
            if (until <= now) return@forEach
            val r = ref(chat) ?: return@forEach
            mutes.put(JSONObject().put("chat", r).put("until", if (until == Long.MAX_VALUE) JSONObject.NULL else until))
        }
        val tabs = JSONArray()
        prefs.customTabs().forEach { tabs.put(JSONObject().put("name", it.name).put("chats", refs(it.chats))) }
        return JSONObject().put("pins", refs(prefs.pinnedIds())).put("archived", refs(prefs.archivedIds()))
            .put("mutes", mutes).put("tabs", tabs)
    }

    /** Puts a restored `settings` object back into the chat settings of an empty phone. */
    fun apply(settings: JSONObject?, prefs: ChatPrefs) {
        settings ?: return
        fun list(name: String): List<String> = settings.optJSONArray(name)?.let { a -> (0 until a.length()).mapNotNull { chatOf(a.getJSONObject(it)) } }.orEmpty()
        prefs.setPinned(list("pins"), true)
        prefs.setArchived(list("archived"), true)
        settings.optJSONArray("mutes")?.let { a ->
            for (i in 0 until a.length()) {
                val m = a.getJSONObject(i)
                val chat = chatOf(m.getJSONObject("chat")) ?: continue
                prefs.restoreMute(chat, if (m.isNull("until")) Long.MAX_VALUE else m.getLong("until"))
            }
        }
        settings.optJSONArray("tabs")?.let { a ->
            for (i in 0 until a.length()) {
                val t = a.getJSONObject(i)
                val chats = t.optJSONArray("chats")?.let { c -> (0 until c.length()).mapNotNull { chatOf(c.getJSONObject(it)) } }.orEmpty()
                prefs.saveTab(null, t.optString("name"), chats)
            }
        }
    }
}

/** Reads the `backup` part of the engine view (`backup_status`). */
internal data class BackupView(
    val moved: Boolean = false,
    val keyHeld: Boolean = false,
    val counter: Long = 0,
    /** Restored friends by contact id: true when the person must scan again in person. */
    val restoredFriends: Map<String, RestoredFriendView> = emptyMap(),
    val returning: List<ReturningGroupView> = emptyList()
) {
    companion object {
        fun parse(json: JSONObject?): BackupView {
            json ?: return BackupView()
            val friends = json.optJSONArray("restored")?.let { a -> (0 until a.length()).map { a.getJSONObject(it) }.associate {
                it.getString("id") to RestoredFriendView(it.optString("name"), it.optBoolean("needs_scan"), it.optString("phase")) } }.orEmpty()
            val groups = json.optJSONArray("returning")?.let { a -> (0 until a.length()).map { a.getJSONObject(it) }.map {
                ReturningGroupView(it.getString("group"), it.optString("name"), it.optString("status")) } }.orEmpty()
            return BackupView(json.optJSONObject("moved") != null, json.optBoolean("key_held"), json.optLong("counter"), friends, groups)
        }
    }
}
internal data class RestoredFriendView(val name: String, val needsScan: Boolean, val phase: String)
internal data class ReturningGroupView(val group: String, val name: String, val status: String)

/**
 * Notices a group return finishing: a group that was `returning` in the last view and is not in this one, while it
 * is now an ordinary group the person is a member of. The prompt it leads to is a prompt only (spec 17, stage 4).
 */
internal fun finishedReturns(before: List<ReturningGroupView>, after: List<ReturningGroupView>, memberGroups: Set<String>): List<String> {
    val still = after.map { it.group }.toSet()
    return before.map { it.group }.filter { it !in still && it in memberGroups }
}

internal const val BackupDayMs = 24L * 60 * 60 * 1000
