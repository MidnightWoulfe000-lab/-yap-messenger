package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

/** The host reads a group's name, description, picture and change lines as the engine reports them. */
class GroupInfoViewTest {
    private fun group(info: JSONObject?, extra: JSONObject.() -> Unit = {}) = JSONObject()
        .put("id", "g1").put("members", 3).put("member", true).put("keys", JSONArray(listOf("aa", "bb", "cc")))
        .put("me", "aa").put("collective", false).apply { if (info != null) put("info", info) }.apply(extra)

    @Test fun aGroupWithNoInfoYetIsCalledNewGroupAndHasNoPicture() {
        val g = parseGroups(JSONArray().put(group(JSONObject().put("name", JSONObject.NULL).put("description", "").put("photo", JSONObject.NULL).put("changes", JSONArray())))).single()
        assertNull(g.info.name)
        assertEquals("New group", groupName(g))
        assertNull(g.info.photoHash)
        assertFalse(g.canEditInfo)
    }

    @Test fun nameDescriptionPictureAndWhoMayEditAreRead() {
        val info = JSONObject().put("name", "Walkers").put("description", "Saturday walks")
            .put("photo", JSONObject().put("hash", "h1").put("size", 5000).put("have", false)).put("changes", JSONArray())
        val g = parseGroups(JSONArray().put(group(info) { put("can_edit_info", true) })).single()
        assertEquals("Walkers", groupName(g))
        assertEquals("Saturday walks", g.info.description)
        assertEquals("h1", g.info.photoHash); assertEquals(5000L, g.info.photoSize); assertFalse(g.info.photoHave)
        assertTrue(g.canEditInfo)
    }

    @Test fun noInfoObjectGivesTheDefaults() {
        assertEquals(GroupInfoView(), parseGroupInfo(null))
    }

    private fun withChanges(vararg changes: JSONObject) = parseGroups(JSONArray().put(group(
        JSONObject().put("name", "Walkers Club").put("description", "").put("photo", JSONObject.NULL).put("changes", JSONArray(changes.toList()))))).single()

    private fun change(event: String, at: Long, author: String, mine: Boolean = false, name: String? = null, description: String? = null, photo: Boolean = false) =
        JSONObject().put("event", event).put("at", at).put("author", author).put("author_name", if (mine) "You" else "Bo").put("mine", mine)
            .put("name", name ?: JSONObject.NULL).put("description", description ?: JSONObject.NULL).put("photo_changed", photo)

    @Test fun eachChangeIsALineNamingWhoMadeItAndPlacedByWhenItWasSeen() {
        val g = withChanges(
            change("e1", 2_000, "bb", name = "Walkers Club"),
            change("e2", 4_000, "aa", mine = true, description = "Saturdays", photo = true),
        )
        val chat = listOf(ChatMessage(true, "before", id = 1, createdAt = 1_000), ChatMessage(false, "between", id = 2, createdAt = 3_000), ChatMessage(true, "after", id = 3, createdAt = 5_000))
        val out = groupLines(g, chat)
        assertEquals(listOf("before", "Bo changed the group name to “Walkers Club”", "between",
            "You changed the group description", "You changed the group picture", "after"), out.map { it.body })
        assertTrue(out.filter { it.notice }.all { !it.mine && it.group })
        assertEquals(out.size, out.map { it.id }.toSet().size)
    }

    @Test fun removingTheDescriptionHasItsOwnWordsAndNoChangesLeavesTheChatAlone() {
        val g = withChanges(change("e1", 1_000, "bb", description = ""))
        assertEquals("Bo removed the group description", groupLines(g, emptyList()).single().body)
        val none = withChanges()
        val chat = listOf(ChatMessage(true, "hi", id = 1, createdAt = 1))
        assertSame(chat, groupLines(none, chat))
        assertSame(chat, groupLines(null, chat))
    }
}

class GroupPeopleViewTest {
    @Test fun membersAreReadWithNamesRolesAndNeverAKey() {
        val g = parseGroups(JSONArray().put(JSONObject()
            .put("id", "g1").put("members", 2).put("member", true).put("keys", JSONArray(listOf("aa", "bb"))).put("me", "aa")
            .put("people", JSONArray()
                .put(JSONObject().put("key", "aa").put("name", "You").put("role", "superadmin").put("me", true))
                .put(JSONObject().put("key", "bb").put("name", "Bo").put("role", "member").put("me", false))))).single()
        assertEquals(listOf("You", "Bo"), g.people.map { it.name })
        assertEquals(listOf("superadmin", "member"), g.people.map { it.role })
        assertEquals("Bo", g.nameOf("bb"))
        assertEquals("Former member", g.nameOf("zz"))
    }

    @Test fun aReceivedGroupMessageCarriesItsSendersName() {
        assertEquals("Alex", ChatMessage(false, "hi", sender = "Alex").sender)
    }
}

class GroupMyNameViewTest {
    @Test fun theNameThisPhoneUsesInAGroupIsReadOrAbsent() {
        val withName = parseGroups(JSONArray().put(JSONObject().put("id", "g1").put("members", 2).put("member", true)
            .put("keys", JSONArray(listOf("aa", "bb"))).put("me", "aa").put("my_name", "Blue Fox"))).single()
        assertEquals("Blue Fox", withName.myName)
        val without = parseGroups(JSONArray().put(JSONObject().put("id", "g1").put("members", 2).put("member", true)
            .put("keys", JSONArray(listOf("aa", "bb"))).put("me", "aa").put("my_name", JSONObject.NULL))).single()
        assertNull(without.myName)
    }

    @Test fun aFriendlyNameIsTwoWordsFromTheLists() {
        repeat(50) {
            val name = FriendlyName.make()
            assertEquals(2, name.split(" ").size)
            assertTrue(name.all { it.isLetter() || it == ' ' })
        }
    }
}
