package org.yapmessenger.app

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue

/** A tiny key-value backing, so the store can be tested without Android. */
internal interface PrefsBacking {
    fun get(key: String): String?
    fun put(key: String, value: String?)
}

internal class MemoryBacking : PrefsBacking {
    private val map = HashMap<String, String>()
    override fun get(key: String) = map[key]
    override fun put(key: String, value: String?) { if (value == null) map.remove(key) else map[key] = value }
}

private class SharedPrefsBacking(context: Context) : PrefsBacking {
    private val prefs = context.getSharedPreferences("chat-prefs", Context.MODE_PRIVATE)
    override fun get(key: String) = prefs.getString(key, null)
    override fun put(key: String, value: String?) { prefs.edit().apply { if (value == null) remove(key) else putString(key, value) }.apply() }
}

/** How long a mute lasts. [Always] never ends by itself. */
internal enum class MuteFor(val label: String, val millis: Long) {
    EightHours("8 hours", 8L * 60 * 60 * 1000),
    OneWeek("1 week", 7L * 24 * 60 * 60 * 1000),
    Always("Always", Long.MAX_VALUE)
}

internal const val MaxPinned = 3

/**
 * What this phone remembers about each chat, kept on this phone only and never sent: archived, pinned,
 * muted, "marked unread" and the unsent draft. It lives beside the encrypted store, not in it, and never
 * touches a message. A chat id is the one the chat list uses ("secure:…" or "group:…").
 */
internal class ChatPrefs(private val backing: PrefsBacking = MemoryBacking(), private val clock: () -> Long = System::currentTimeMillis) {
    // Compose reads [version] so every screen showing these flags redraws when one changes.
    private var version by mutableIntStateOf(0)
    private val archived = LinkedHashSet(read("archived"))
    private val pinned = ArrayList(read("pinned"))
    private val muted = HashMap<String, Long>().apply {
        read("muted").forEach { line -> line.substringAfterLast('=', "").toLongOrNull()?.let { put(line.substringBeforeLast('='), it) } }
    }
    private val unread = LinkedHashSet(read("unread"))
    private val drafts = HashMap<String, String>().apply { read("draft_ids").forEach { id -> backing.get("draft:$id")?.let { put(id, it) } } }
    private val tabs = ArrayList(read("tab_ids").map { id -> ChatTab(id, backing.get("tab:$id:name").orEmpty(), read("tab:$id:chats")) })

    private fun read(key: String): List<String> = backing.get(key)?.split('\n')?.filter { it.isNotEmpty() }.orEmpty()
    private fun write(key: String, items: Collection<String>) = backing.put(key, items.takeIf { it.isNotEmpty() }?.joinToString("\n"))
    private fun changed() { version++ }

    fun isArchived(id: String): Boolean { version; return id in archived }
    fun archivedIds(): Set<String> { version; return archived.toSet() }
    /** Pinned chats, first pinned first. */
    fun pinnedIds(): List<String> { version; return pinned.toList() }
    fun isPinned(id: String): Boolean { version; return id in pinned }
    fun isMarkedUnread(id: String): Boolean { version; return id in unread }
    fun isMuted(id: String, now: Long = clock()): Boolean { version; return (muted[id] ?: return false) > now }
    fun draft(id: String): String { version; return drafts[id].orEmpty() }
    /** The person's own tabs, in the order they were made. */
    fun customTabs(): List<ChatTab> { version; return tabs.toList() }

    /** Saves a tab of chats under [name]; a null [id] makes a new one. Returns its id. */
    fun saveTab(id: String?, name: String, chats: Collection<String>): String {
        val key = id ?: java.util.UUID.randomUUID().toString().take(8)
        val tab = ChatTab(key, name.trim().take(MaxTabName), chats.distinct())
        val at = tabs.indexOfFirst { it.id == key }
        if (at >= 0) tabs[at] = tab else tabs.add(tab)
        backing.put("tab:$key:name", tab.name); write("tab:$key:chats", tab.chats); write("tab_ids", tabs.map { it.id }); changed()
        return key
    }

    fun deleteTab(id: String) {
        if (!tabs.removeAll { it.id == id }) return
        backing.put("tab:$id:name", null); backing.put("tab:$id:chats", null); write("tab_ids", tabs.map { it.id }); changed()
    }

    fun setArchived(ids: Collection<String>, on: Boolean) {
        if (on) { archived.addAll(ids); pinned.removeAll(ids.toSet()); write("pinned", pinned) } else archived.removeAll(ids.toSet())
        write("archived", archived); changed()
    }

    /** Pins or unpins [ids]. Returns false, changing nothing, when that would pin more than [MaxPinned] chats. */
    fun setPinned(ids: Collection<String>, on: Boolean): Boolean {
        val next = pinChange(pinned, ids, on, MaxPinned) ?: return false
        pinned.clear(); pinned.addAll(next)
        write("pinned", pinned); changed()
        return true
    }

    fun setMuted(ids: Collection<String>, mute: MuteFor?) {
        val until = mute?.let { if (it.millis == Long.MAX_VALUE) Long.MAX_VALUE else clock() + it.millis }
        ids.forEach { if (until == null) muted.remove(it) else muted[it] = until }
        write("muted", muted.map { "${it.key}=${it.value}" }); changed()
    }

    /** Every mute with the time it ends (the largest number is "always"). Used by the profile backup. */
    fun mutedUntil(): Map<String, Long> { version; return muted.toMap() }

    /** Puts back a mute read from a backup, keeping its end time. */
    fun restoreMute(id: String, until: Long) {
        muted[id] = until
        write("muted", muted.map { "${it.key}=${it.value}" }); changed()
    }

    fun setMarkedUnread(ids: Collection<String>, on: Boolean) {
        if (on) unread.addAll(ids) else unread.removeAll(ids.toSet())
        write("unread", unread); changed()
    }

    fun setDraft(id: String, text: String) {
        if (text.isBlank()) { if (drafts.remove(id) == null) return; backing.put("draft:$id", null) } else { if (drafts[id] == text) return; drafts[id] = text; backing.put("draft:$id", text) }
        write("draft_ids", drafts.keys); changed()
    }

    companion object {
        fun on(context: Context) = ChatPrefs(SharedPrefsBacking(context.applicationContext))
    }
}

/** A tab the person made themselves, holding the chats they chose. Kept on this phone only. */
internal data class ChatTab(val id: String, val name: String, val chats: List<String>)

internal const val MaxTabName = 24
