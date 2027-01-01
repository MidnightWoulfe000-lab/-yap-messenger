package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How flares are grouped into the circles on Chats, and which one the viewer shows next. */
class FlareStoriesTest {
    private fun friend(id: String, who: String, at: Long) = FlarePost(id, FlareKind.Photo, FlareSource.Friend, "Test $who", who, at, null)
    private fun nearby(id: String, at: Long, poster: String = "x") = FlarePost(id, FlareKind.Photo, FlareSource.Nearby, "Test $poster", poster, at, null)
    private fun own(id: String, at: Long) = FlarePost(id, FlareKind.Photo, FlareSource.Friend, "Your flare", "", at, null, own = true)

    private val seen = HashSet<String>()
    private var posts = listOf<FlarePost>()
    private var mine = listOf<FlarePost>()
    private fun stories() = flareStories(posts, mine) { it in seen }
    private fun keys() = stories().inRowOrder().map { it.key }

    /** Nearby n1 n2; Ana a1 a2 (newest); Ben b1; Cal c1 (seen). */
    private fun sample() {
        posts = listOf(nearby("n2", 20, "y"), nearby("n1", 10), friend("a1", "ana", 30), friend("a2", "ana", 90), friend("b1", "ben", 50), friend("c1", "cal", 80))
        seen += "c1"
    }

    @Test fun oneCircleForNearbyAndOneForEachFriendOldestFirstInside() {
        sample()
        assertEquals(listOf("nearby", "friend:ana", "friend:ben", "friend:cal"), keys())
        assertEquals(listOf("n1", "n2"), stories().nearby!!.posts.map { it.id })
        assertEquals(listOf("a1", "a2"), stories().group("friend:ana")!!.posts.map { it.id })
        assertNull(stories().own)
    }

    @Test fun friendsWithSomethingNewComeFirstNewestFirstThenTheRestNewestFirst() {
        sample()
        posts = posts + friend("d1", "dee", 40)
        seen += "d1"
        assertEquals(listOf("nearby", "friend:ana", "friend:ben", "friend:cal", "friend:dee"), keys())
        posts = posts + friend("c2", "cal", 100)
        assertEquals("something new from Cal moves them to the front", listOf("nearby", "friend:cal", "friend:ana", "friend:ben", "friend:dee"), keys())
        seen += listOf("a1", "a2", "c2", "b1")
        assertEquals(listOf("nearby", "friend:cal", "friend:ana", "friend:ben", "friend:dee"), keys())
    }

    @Test fun thereIsNoNearbyCircleWithNothingNearby() {
        posts = listOf(friend("a1", "ana", 1))
        assertNull(stories().nearby)
        assertEquals(listOf("friend:ana"), keys())
    }

    @Test fun descriptionsSayWhatTheRingShows() {
        assertEquals("Maya, 2 new flares", friendStoryDescription("Maya", 2))
        assertEquals("Maya, 1 new flare", friendStoryDescription("Maya", 1))
        assertEquals("Maya, flares, all seen", friendStoryDescription("Maya", 0))
        assertEquals("Nearby, 3 flares, 2 new", nearbyStoryDescription(3, 2))
        assertEquals("Nearby, 1 flare, all seen", nearbyStoryDescription(1, 0))
    }

    private fun walk(start: FlareViewing?): List<String> {
        var at = start
        val shown = mutableListOf<String>()
        while (at != null) { shown += at.id; seen += at.id; at = FlareSequence.next(at, stories()) }
        return shown
    }

    @Test fun nextGoesThroughTheCircleThenTheOtherNewCirclesInRowOrderThenCloses() {
        sample()
        posts = posts + friend("d1", "dee", 5)
        seen += "d1"
        assertEquals(listOf("a1", "a2", "b1"), walk(FlareSequence.open(stories(), "friend:ana")))
    }

    @Test fun openedOnNearbyItCarriesOnIntoTheNewFriends() {
        sample()
        assertEquals(listOf("n1", "n2", "a1", "a2", "b1"), walk(FlareSequence.open(stories(), "nearby")))
    }

    @Test fun openedOnACircleWithNothingNewItPlaysThatOneAndCloses() {
        sample()
        seen += listOf("a1", "a2")
        assertEquals(listOf("a1", "a2"), walk(FlareSequence.open(stories(), "friend:ana")))
        assertEquals(listOf("c1"), walk(FlareSequence.open(stories(), "friend:cal")))
    }

    @Test fun itStartsAtTheFirstOneNotYetSeen() {
        sample()
        seen += "a1"
        assertEquals("a2", FlareSequence.open(stories(), "friend:ana")!!.id)
    }

    @Test fun yourOwnPlayAloneAndACircleThatIsNotThereDoesNotOpen() {
        sample()
        mine = listOf(own("o1", 1), own("o2", 2))
        assertEquals(listOf("o1", "o2"), walk(FlareSequence.open(stories(), OwnStoryKey)))
        assertNull(FlareSequence.open(stories(), "friend:nobody"))
    }

    @Test fun previousGoesBackWithinTheCircleThenToTheEndOfTheOneBeforeThenStartsAgain() {
        sample()
        var at = FlareSequence.open(stories(), "friend:ana")!!
        at = FlareSequence.next(at, stories())!!
        at = FlareSequence.next(at, stories())!!
        assertEquals("b1", at.id)
        at = FlareSequence.previous(at, stories())!!
        assertEquals("a2", at.id)
        at = FlareSequence.previous(at, stories())!!
        assertEquals("a1", at.id)
        val again = FlareSequence.previous(at, stories())!!
        assertEquals("a1", again.id)
        assertEquals("played again from the start", at.run + 1, again.run)
    }

    @Test fun aFlareThatGoesWhileOnScreenGivesWayToTheNext() {
        sample()
        posts = posts + friend("a3", "ana", 95)
        var at = FlareSequence.open(stories(), "friend:ana")!!
        at = FlareSequence.next(at, stories())!!
        assertEquals("a2", at.id)
        posts = posts.filter { it.id != "a2" }
        val after = FlareSequence.reconcile(at, stories())!!
        assertEquals("a3", after.id)
        assertEquals("a tap at that moment does not skip another", "a3", FlareSequence.next(at, stories())!!.id)
        assertEquals("a3", FlareSequence.previous(at, stories())!!.id)
    }

    @Test fun theLastOfACircleGoingMovesToTheNextCircleAndTheVeryLastCloses() {
        sample()
        var at = FlareSequence.open(stories(), "friend:ana")!!
        at = FlareSequence.next(at, stories())!!
        posts = posts.filter { it.id != "a2" }
        assertEquals("the one left of Ana's is behind, so on to Ben", "b1", FlareSequence.reconcile(at, stories())!!.id)
        posts = posts.filter { it.posterId != "ana" && it.posterId != "ben" }
        assertNull(FlareSequence.reconcile(at, stories()))
        posts = emptyList()
        assertNull(FlareSequence.next(at, stories()))
        assertNull(FlareSequence.previous(at, stories()))
    }

    @Test fun aCircleThatEmptiedBeforeItsTurnIsPassedOver() {
        sample()
        val at = FlareSequence.open(stories(), "nearby")!!
        posts = posts.filter { it.posterId != "ana" }
        assertEquals(listOf("n1", "n2", "b1"), walk(at))
    }

    @Test fun aFlareArrivingWhileWatchingIsPlayedInItsTurn() {
        posts = listOf(friend("a1", "ana", 1))
        val at = FlareSequence.open(stories(), "friend:ana")!!
        posts = posts + friend("a2", "ana", 2)
        assertEquals(listOf("a1", "a2"), walk(FlareSequence.reconcile(at, stories())))
    }

    @Test fun aNotificationPlaysOnlyTheFriendsWithSomethingNew() {
        sample()
        assertEquals(listOf("a1", "a2", "b1"), walk(FlareSequence.openUnseenFriends(stories())))
        assertTrue(seen.containsAll(listOf("a1", "a2", "b1")))
        assertNull("nothing new left: stay on Chats", FlareSequence.openUnseenFriends(stories()))
    }
}
