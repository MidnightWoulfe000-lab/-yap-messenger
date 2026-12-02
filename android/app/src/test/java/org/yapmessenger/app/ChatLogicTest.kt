package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatLogicTest {
    private fun chat(id: String, waiting: Boolean = false) = ChatSummary(id, id, "", waiting = waiting)
    private fun msg(id: Long, body: String, mine: Boolean = false, notice: Boolean = false) = ChatMessage(mine, body, id = id, notice = notice)

    @Test fun tappingAddsAndRemovesFromSelection() {
        assertEquals(listOf("a", "b"), toggled(listOf("a"), "b"))
        assertEquals(emptyList<String>(), toggled(listOf("a"), "a"))
    }

    @Test fun pinChangeRespectsTheLimit() {
        assertEquals(listOf("a", "b"), pinChange(listOf("a"), listOf("b"), true, 3))
        assertNull(pinChange(listOf("a", "b", "c"), listOf("d"), true, 3))
        assertEquals(listOf("a", "b", "c"), pinChange(listOf("a", "b", "c"), listOf("b"), true, 3))
        assertEquals(listOf("a"), pinChange(listOf("a", "b"), listOf("b"), false, 3))
    }

    @Test fun pinButtonUnpinsOnlyWhenEverythingChosenIsPinned() {
        assertTrue(selectionAllPinned(listOf("a", "b"), listOf("a", "b")))
        assertEquals(false, selectionAllPinned(listOf("a"), listOf("a", "b")))
        assertEquals(false, selectionAllPinned(listOf("a"), emptyList()))
    }

    @Test fun mainListHidesArchivedAndPutsPinnedFirstInPinOrder() {
        val chats = listOf("a", "b", "c", "d").map(::chat)
        assertEquals(listOf("c", "a", "d"), mainList(chats, setOf("b"), listOf("c")).map { it.id })
        assertEquals(listOf("d", "c", "a"), mainList(chats, setOf("b"), listOf("d", "c")).map { it.id })
        assertEquals(listOf("b"), archivedList(chats, setOf("b")).map { it.id })
    }

    @Test fun waitingRequestsCannotBeSelected() {
        assertEquals(false, selectable(chat("waiting:x", waiting = true)))
        assertTrue(selectable(chat("group:y")))
    }

    @Test fun aDraftReplacesTheSnippet() {
        assertEquals("Draft: " to "hi there", listSnippet("last message", " hi\nthere "))
        assertEquals(null to "last message", listSnippet("last message", "  "))
    }

    @Test fun searchFindsOnlyTextMessagesIgnoringCase() {
        val list = listOf(msg(1, "Coffee at ten"), msg(2, "Notice about coffee", notice = true), msg(3, "no match"), msg(4, "more COFFEE"))
        assertEquals(listOf(0, 3), searchMatches(list, "coffee"))
        assertEquals(emptyList<Int>(), searchMatches(list, "  "))
    }

    @Test fun matchStepsWrapRound() {
        assertEquals(2, stepMatch(0, 3, up = true))
        assertEquals(0, stepMatch(2, 3, up = false))
        assertEquals(0, stepMatch(0, 0, up = true))
    }

    @Test fun copyJoinsSelectedTextsOldestFirst() {
        val list = listOf(msg(1, "one"), msg(2, "two"), msg(3, "three"))
        assertEquals("one\nthree", selectionCopyText(list, setOf(3L, 1L)))
    }

    @Test fun newMessagesCountOnlyOthersAfterWhatWasSeen() {
        val list = listOf(msg(1, "a"), msg(2, "b"), msg(3, "mine", mine = true), msg(4, "c"), msg(5, "line", notice = true))
        assertEquals(1, newSince(list, 3))
        assertEquals(3, newSince(list, 0))
        assertEquals(0, newSince(list, 9))
    }

    @Test fun findsWebAddressesEmailsAndPhoneNumbers() {
        val text = "See https://yap.example/a?b=1, mail sam@example.org or call +44 7700 900123."
        val links = findLinks(text)
        assertEquals(listOf(LinkKind.Web, LinkKind.Email, LinkKind.Phone), links.map { it.kind })
        assertEquals("https://yap.example/a?b=1", text.substring(links[0].start, links[0].end))
        assertEquals("mailto:sam@example.org", links[1].target)
        assertEquals("tel:+447700900123", links[2].target)
    }

    @Test fun wwwAddressesGetHttpsAndTrailingPunctuationIsLeftOut() {
        val links = findLinks("go to www.example.com.")
        assertEquals(1, links.size)
        assertEquals("https://www.example.com", links[0].target)
    }

    @Test fun shortNumbersAndPlainTextAreNotLinks() {
        assertEquals(emptyList<LinkSpan>(), findLinks("Meet at 10 or 11, room 4. Total 1234"))
    }

    @Test fun onlyWebLinksUseHttpAndNoOtherSchemeIsMade() {
        assertTrue(findLinks("javascript:alert(1) file:///etc/passwd intent://x").isEmpty())
    }

    @Test fun numbersInsideAnAddressAreNotSeparateLinks() {
        val links = findLinks("https://example.com/123456789012")
        assertEquals(listOf(LinkKind.Web), links.map { it.kind })
    }
}
