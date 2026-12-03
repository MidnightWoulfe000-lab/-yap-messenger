package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatPrefsTest {
    private var now = 1_000L
    private fun store(backing: PrefsBacking = MemoryBacking()) = ChatPrefs(backing) { now }

    @Test fun archiveAndUnarchiveSurviveReopening() {
        val backing = MemoryBacking()
        store(backing).setArchived(listOf("secure:a", "group:b"), true)
        val again = store(backing)
        assertTrue(again.isArchived("secure:a"))
        again.setArchived(listOf("secure:a"), false)
        assertFalse(store(backing).isArchived("secure:a"))
        assertTrue(store(backing).isArchived("group:b"))
    }

    @Test fun tabsAreMadeEditedAndDeletedAndSurviveReopening() {
        val backing = MemoryBacking()
        val id = store(backing).saveTab(null, "  Family  ", listOf("secure:a", "group:b", "secure:a"))
        val tab = store(backing).customTabs().single()
        assertEquals(ChatTab(id, "Family", listOf("secure:a", "group:b")), tab)
        store(backing).saveTab(id, "Home", listOf("group:b"))
        assertEquals(listOf(ChatTab(id, "Home", listOf("group:b"))), store(backing).customTabs())
        store(backing).saveTab(null, "Work", emptyList())
        assertEquals(listOf("Home", "Work"), store(backing).customTabs().map { it.name })
        store(backing).deleteTab(id)
        assertEquals(listOf("Work"), store(backing).customTabs().map { it.name })
    }

    @Test fun archivingUnpins() {
        val p = store()
        p.setPinned(listOf("a"), true)
        p.setArchived(listOf("a"), true)
        assertFalse(p.isPinned("a"))
    }

    @Test fun nothingIsPinnedPastTheLimitAndRefusalChangesNothing() {
        val p = store()
        assertTrue(p.setPinned(listOf("a", "b", "c"), true))
        assertFalse(p.setPinned(listOf("d"), true))
        assertEquals(listOf("a", "b", "c"), p.pinnedIds())
        assertTrue(p.setPinned(listOf("b"), false))
        assertTrue(p.setPinned(listOf("d"), true))
        assertEquals(listOf("a", "c", "d"), p.pinnedIds())
    }

    @Test fun muteEndsOnTime() {
        val p = store()
        p.setMuted(listOf("a"), MuteFor.EightHours)
        p.setMuted(listOf("b"), MuteFor.Always)
        assertTrue(p.isMuted("a"))
        now += MuteFor.EightHours.millis + 1
        assertFalse(p.isMuted("a"))
        assertTrue(p.isMuted("b"))
        p.setMuted(listOf("b"), null)
        assertFalse(p.isMuted("b"))
    }

    @Test fun muteSurvivesReopening() {
        val backing = MemoryBacking()
        store(backing).setMuted(listOf("secure:x"), MuteFor.OneWeek)
        assertTrue(store(backing).isMuted("secure:x"))
    }

    @Test fun markedUnreadIsAFlagThatCanBeCleared() {
        val p = store()
        p.setMarkedUnread(listOf("a", "b"), true)
        assertTrue(p.isMarkedUnread("a"))
        p.setMarkedUnread(listOf("a"), false)
        assertFalse(p.isMarkedUnread("a"))
        assertTrue(p.isMarkedUnread("b"))
    }

    @Test fun eachChatKeepsItsOwnDraft() {
        val backing = MemoryBacking()
        val p = store(backing)
        p.setDraft("secure:a", "hello")
        p.setDraft("group:b", "line one\nline two")
        assertEquals("hello", store(backing).draft("secure:a"))
        assertEquals("line one\nline two", store(backing).draft("group:b"))
        assertEquals("", p.draft("secure:c"))
        p.setDraft("secure:a", "  ")
        assertEquals("", store(backing).draft("secure:a"))
        assertEquals("line one\nline two", store(backing).draft("group:b"))
    }
}
