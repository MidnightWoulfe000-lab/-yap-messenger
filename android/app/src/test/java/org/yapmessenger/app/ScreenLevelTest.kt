package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenLevelTest {
    private val tabs = listOf("chats", "network", "settings")
    private val pushed = listOf(
        "conversation", "pairing", "group_join", "group_create", "profile", "preference",
        "details", "group", "contact_identity", "connections", "licences",
        "group_settings", "group_edit", "group_invite"
    )
    private val all = tabs + pushed

    @Test fun mainTabsAreSiblingsOfEachOther() {
        for (a in tabs) for (b in tabs) assertEquals("$a to $b", ScreenMove.Sibling, screenMove(a, b))
    }

    @Test fun everyOtherPageIsPushedOverTheTabs() {
        for (page in pushed) for (tab in tabs) {
            assertEquals("$tab to $page", ScreenMove.Push, screenMove(tab, page))
            assertEquals("$page to $tab", ScreenMove.Pop, screenMove(page, tab))
        }
    }

    @Test fun backIsTheExactReverseOfOpenForEveryPair() {
        for (a in all) for (b in all) {
            val open = screenMove(a, b)
            val back = screenMove(b, a)
            when (open) {
                ScreenMove.Push -> assertEquals("$a to $b", ScreenMove.Pop, back)
                ScreenMove.Pop -> assertEquals("$a to $b", ScreenMove.Push, back)
                ScreenMove.Sibling -> assertEquals("$a to $b", ScreenMove.Sibling, back)
            }
        }
    }

    @Test fun deeperPagesSitOnShallowerOnes() {
        assertTrue(screenLevel("details") > screenLevel("conversation"))
        assertTrue(screenLevel("group_settings") > screenLevel("group"))
        assertTrue(screenLevel("group_edit") > screenLevel("group"))
        assertTrue(screenLevel("licences") > screenLevel("preference"))
        assertTrue(screenLevel("connections") > screenLevel("preference"))
        assertTrue(screenLevel("connections") > screenLevel("conversation"))
        assertTrue(screenLevel("profile") > screenLevel("settings"))
    }

    @Test fun anUnknownScreenIsTreatedAsATab() {
        assertEquals(0, screenLevel("something new"))
    }

    @Test fun theChatSheetDoesNotMoveWhenDetailsOpensOrCloses() {
        // Open: details rises, the chat under it only fades.
        assertEquals(SheetMotion(rises = true, drops = false), sheetMotion("details", "conversation", "details"))
        assertEquals(SheetMotion(rises = false, drops = false), sheetMotion("conversation", "conversation", "details"))
        // Back: details drops, the chat returning does not spring up again.
        assertEquals(SheetMotion(rises = false, drops = true), sheetMotion("details", "details", "conversation"))
        assertEquals(SheetMotion(rises = false, drops = false), sheetMotion("conversation", "details", "conversation"))
    }

    @Test fun pairingDropsWhenGoingBackToSettingsAsToChats() {
        for (tab in listOf("settings", "chats")) {
            assertEquals(SheetMotion(rises = true, drops = false), sheetMotion("pairing", tab, "pairing"))
            assertEquals(SheetMotion(rises = false, drops = true), sheetMotion("pairing", "pairing", tab))
            assertFalse(sheetMotion(tab, "pairing", tab).rises)
        }
    }

    @Test fun siblingsAndStillScreensMoveNoSheet() {
        assertEquals(SheetMotion(false, false), sheetMotion("network", "chats", "network"))
        assertEquals(SheetMotion(false, false), sheetMotion("chats", "chats", "network"))
        assertEquals(SheetMotion(false, false), sheetMotion("conversation", "conversation", "conversation"))
        // A swap between two pages at the same level (pairing, then the new chat) is a fade, not a rise.
        assertEquals(SheetMotion(false, false), sheetMotion("conversation", "pairing", "conversation"))
    }
}
