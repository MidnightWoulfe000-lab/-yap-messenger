package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MessageExtrasTest {
    private fun msg(id: String, mine: Boolean, vararg r: ReactionRef) = ChatMessage(mine, "t", msgId = id, reactions = r.toList())

    @Test fun aQuoteIsOneShortCleanLine() {
        assertEquals("one two three", quoteOf("  one\ntwo\u0007  three \n"))
        assertEquals(100, quoteOf("a".repeat(500)).codePointCount(0, quoteOf("a".repeat(500)).length))
        assertTrue(quoteOf("x".repeat(500)).endsWith("\u2026"))
        val emoji = "\uD83D\uDE00".repeat(300)
        val q = quoteOf(emoji)
        assertEquals(100, q.codePointCount(0, q.length))
        assertTrue("fits the 400-byte limit", q.toByteArray().size <= 400)
        assertEquals("short", quoteOf("short"))
    }

    @Test fun sixQuickReactionsAreOffered() {
        assertEquals(6, QuickReactions.size)
        assertEquals(6, QuickReactions.toSet().size)
    }

    @Test fun chipsGroupByEmojiAndMarkMine() {
        val chips = reactionChips(listOf(ReactionRef("a", "x"), ReactionRef("b", "y"), ReactionRef("me", "x")))
        assertEquals(listOf(Triple("x", 2, true), Triple("y", 1, false)), chips)
        assertEquals(emptyList<Triple<String, Int, Boolean>>(), reactionChips(emptyList()))
    }

    @Test fun reactionsAreReadFromTheEndpointView() {
        val json = org.json.JSONArray("""[{"who":"me","emoji":"a","at":1},{"who":"k","emoji":"b","at":2}]""")
        // org.json is stubbed on the JVM test classpath only if the dependency is present
        assertEquals(listOf(ReactionRef("me", "a"), ReactionRef("k", "b")), parseReactions(json))
        assertEquals(emptyList<ReactionRef>(), parseReactions(null))
    }

    @Test fun onlyOthersReactionsOnMyOwnMessagesCount() {
        val list = listOf(
            msg("m1", true, ReactionRef("them", "x"), ReactionRef("me", "y")),
            msg("m2", false, ReactionRef("them", "z"))
        )
        assertEquals(setOf("secure:c|m1|them|x"), reactionKeys("secure:c", list))
    }

    @Test fun aNewReactionAlertsOnceAndNeverFirstLookInForegroundOrMuted() {
        val before = setOf("secure:a|m|them|x")
        val now = before + "secure:a|m|other|y" + "group:g|n|k|z"
        assertEquals(emptyList<String>(), chatsWithNewReactions(null, now, false, true) { false })
        assertEquals(listOf("group:g", "secure:a"), chatsWithNewReactions(before, now, false, true) { false })
        assertEquals(emptyList<String>(), chatsWithNewReactions(before, now, true, true) { false })
        assertEquals(emptyList<String>(), chatsWithNewReactions(before, now, false, false) { false })
        assertEquals(listOf("group:g"), chatsWithNewReactions(before, now, false, true) { it == "secure:a" })
        assertEquals(emptyList<String>(), chatsWithNewReactions(now, now, false, true) { false })
        // a removed or replaced reaction is not a new one
        assertEquals(emptyList<String>(), chatsWithNewReactions(now, before, false, true) { false })
    }
}
