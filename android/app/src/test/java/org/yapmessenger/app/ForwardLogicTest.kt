package org.yapmessenger.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ForwardLogicTest {
    private fun chat(id: String, at: Long, group: Boolean = false, removed: Boolean = false, waiting: Boolean = false) =
        ChatSummary(id, id, "", group = group, removed = removed, waiting = waiting, lastAt = at)

    private val all = listOf(
        chat("a", 10), chat("b", 90), chat("g1", 50, group = true), chat("c", 80), chat("d", 70), chat("e", 60), chat("f", 5),
        chat("old", 100), chat("gone", 1, group = true, removed = true), chat("waiting:w", 0, group = true, waiting = true)
    )

    @Test fun recentAvatarsAreTheSixMostRecentAndNeverArchivedOrUnavailable() {
        val r = forwardRecent(all, setOf("old"))
        assertEquals(listOf("b", "c", "d", "e", "g1", "a"), r.map { it.id })
        assertTrue(r.none { it.removed || it.waiting || it.id == "old" })
    }

    @Test fun theFullListHasGroupsAndFriendsWithArchivedLast() {
        val s = forwardSections(all, setOf("old"), "")
        assertEquals(listOf("Groups", "Friends"), s.map { it.title })
        assertEquals(listOf("g1"), s[0].chats.map { it.id })
        assertEquals(listOf("b", "c", "d", "e", "a", "f", "old"), s[1].chats.map { it.id })
        assertTrue(s.flatMap { it.chats }.none { it.removed || it.waiting })
    }

    @Test fun searchGivesOneListWithoutHeadings() {
        val s = forwardSections(all, setOf("old"), " D ")
        assertEquals(1, s.size)
        assertNull(s[0].title)
        assertEquals(listOf("d", "old"), s[0].chats.map { it.id })
        assertTrue(forwardSections(all, emptySet(), "zzz").isEmpty())
    }

    @Test fun aJsonNullIsNoTextAtAll() {
        val o = JSONObject("""{"reply_to":null,"reply_quote":null,"id":"ab","empty":""}""")
        assertNull(optText(o, "reply_to"))
        assertNull(optText(o, "reply_quote"))
        assertNull(optText(o, "missing"))
        assertNull(optText(o, "empty"))
        assertEquals("ab", optText(o, "id"))
    }

    @Test fun onlyOneEmojiIsAccepted() {
        listOf("\uD83D\uDC4D", "\u2764\uFE0F", "\uD83D\uDC4D\uD83C\uDFFD", "\uD83C\uDDEC\uD83C\uDDE7", "1\uFE0F\u20E3",
            "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67\u200D\uD83D\uDC66", "\uD83D\uDC68\uD83C\uDFFD\u200D\uD83D\uDC69\uD83C\uDFFD\u200D\uD83D\uDC67\uD83C\uDFFD\u200D\uD83D\uDC66\uD83C\uDFFD",
            "\uD83C\uDFF3\uFE0F\u200D\uD83C\uDF08").forEach { assertTrue(it, isSingleEmoji(it)) }
        listOf("", "a", "ab", "\uD83D\uDC4D\uD83D\uDC4D", "\uD83D\uDC4Da", " \uD83D\uDC4D", "\uD83D\uDC4D\u200D", "\uD83C\uDDEC", "1", "\uD83C\uDFFD",
            "\uD83D\uDE00\uD83D\uDE00\uD83D\uDE00").forEach { assertFalse(it, isSingleEmoji(it)) }
    }
}
