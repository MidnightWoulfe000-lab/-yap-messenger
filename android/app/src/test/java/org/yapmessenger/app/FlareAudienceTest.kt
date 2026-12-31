package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class FlareAudienceTest {
    private val maya = FlareFriend("m", "Maya")
    private val ravi = FlareFriend("r", "Ravi")
    private val sam = FlareFriend("s", "Sam")
    private val priya = FlareFriend("p", "priya")
    private val three = listOf(maya, ravi, sam)
    private val none = FlareAudience()

    @Test fun nothingIsTickedToStartWith() {
        assertFalse(none.public)
        assertEquals(FriendsTick.None, none.tick(three))
        assertFalse(none.any(three))
        assertEquals("Choose who gets it", none.summary(three))
    }

    @Test fun yourFriendsTicksAndUnticksEveryone() {
        val all = none.toggleAll(three)
        assertEquals(FriendsTick.All, all.tick(three))
        assertNull("null means all friends", all.recipients(three))
        assertEquals("All friends", all.summary(three))
        assertEquals("Public, all friends", all.togglePublic().summary(three))
        assertEquals(FriendsTick.None, all.toggleAll(three).tick(three))
    }

    @Test fun yourFriendsFromSomeTicksTheRest() {
        assertNull(none.toggle("m", three).toggleAll(three).recipients(three))
    }

    @Test fun untickingOneFromAllLeavesTheOthers() {
        val two = none.toggleAll(three).toggle("r", three)
        assertEquals(FriendsTick.Some, two.tick(three))
        assertEquals(listOf("m", "s"), two.recipients(three))
        assertEquals("Maya and Sam", two.summary(three))
    }

    @Test fun tickingTheLastOneByHandIsAll() {
        val each = none.toggle("m", three).toggle("r", three).toggle("s", three)
        assertEquals(FriendsTick.All, each.tick(three))
        assertNull(each.recipients(three))
    }

    @Test fun aNewFriendIsNeverAddedToAChoice() {
        val four = three + priya
        val all = none.toggleAll(three)
        assertEquals(FriendsTick.Some, all.tick(four))
        assertEquals(listOf("m", "r", "s"), all.recipients(four))
        assertEquals(listOf("m"), none.toggle("m", three).recipients(four))
    }

    @Test fun onlyReadyContactsAreOfferedUnderTheirOwnIds() {
        val contacts = listOf(SecureContact("m", "Maya", true, "", "", ""), SecureContact("p", "Priya", false, "Pairing", "", ""))
        val friends = flareFriends(contacts)
        assertEquals(listOf("m"), friends.map { it.id })
        assertEquals(listOf("Maya"), friends.map { it.name })
        assertEquals(listOf("m"), none.toggle("m", friends).toggle("m", friends).toggle("m", friends).ticked.toList())
        assertEquals("All 1 ready friend is all friends", null, none.toggleAll(friends).recipients(friends))
    }

    @Test fun aRemovedFriendsTickIsDroppedAndDoesNotComeBack() {
        val two = none.toggle("m", three).toggle("r", three)
        val after = two.keeping(listOf(ravi, sam))
        assertEquals(setOf("r"), after.ticked)
        assertEquals("Ravi", after.summary(listOf(ravi, sam)))
        assertEquals(listOf("r"), after.recipients(three))
        val empty = after.keeping(listOf(maya, sam))
        assertFalse(empty.any(listOf(maya, sam)))
        assertEquals("Choose who gets it", empty.summary(three))
        assertFalse(empty.modes(three).friends)
    }

    @Test fun aPartialChoiceNeverBecomesAllWhenFriendsGo() {
        val two = none.toggle("m", three).toggle("r", three)
        val left = listOf(maya, ravi)
        assertEquals(FriendsTick.All, two.tick(left))
        assertEquals("still exactly the ids ticked", listOf("m", "r"), two.recipients(left))
        assertEquals("Maya and Ravi", two.summary(left))
    }

    @Test fun aTickedFriendWhoHasGoneIsNotSent() {
        val two = none.toggle("m", three).toggle("r", three)
        assertEquals(listOf("r"), two.recipients(listOf(ravi, sam)))
        assertFalse(none.toggle("m", three).any(listOf(ravi, sam)))
        assertFalse(none.toggle("m", three).modes(listOf(ravi, sam)).any)
    }

    @Test fun publicAndFriendsCanGoTogether() {
        assertEquals(FlareModes(nearby = true, friends = false), none.togglePublic().modes(three))
        assertEquals(FlareModes(nearby = true, friends = true), none.togglePublic().toggle("m", three).modes(three))
        assertEquals("Public", none.togglePublic().summary(three))
        assertEquals("Public, Maya", none.togglePublic().toggle("m", three).summary(three))
    }

    @Test fun theSummaryCountsThoseItDoesNotName() {
        val many = three + priya + (1..2).map { FlareFriend("x$it", "Zed $it") }
        val chosen = listOf("m", "r", "s").fold(none) { a, id -> a.toggle(id, many) }
        assertEquals("Maya, Ravi and 1 other", chosen.summary(many))
        assertEquals("Maya, priya and 3 others", listOf("p", "m", "r", "s", "x1").fold(none) { a, id -> a.toggle(id, many) }.summary(many))
    }

    @Test fun thereIsNoMaximum() {
        val many = (1..300).map { FlareFriend("$it", "Friend $it") }
        assertEquals(299, many.drop(1).fold(none) { a, f -> a.toggle(f.id, many) }.recipients(many)!!.size)
    }

    @Test fun searchingMatchesAsForwardDoesAndSortsByName() {
        val all = listOf(sam, priya, ravi, maya)
        assertEquals(listOf("Maya", "priya", "Ravi", "Sam"), FlareAudience.matching(all, "").map { it.name })
        assertEquals(listOf("Maya", "priya"), FlareAudience.matching(all, " YA ").map { it.name })
        assertTrue(FlareAudience.matching(all, "zz").isEmpty())
    }
}
