package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Your own posts, kept to be watched again: how long, and everything that deletes them. */
class FlareOwnTest {
    private var clock = 1_000_000L
    private var secure = false
    private val deleted = mutableListOf<File>()
    private var copies = 0
    private fun session() = FlareSession({ clock }, { clock }, { secure }, { deleted += it }).apply { switchOn(true) }
    private val file = File("own.webp")

    private fun FlareSession.keep(route: FlareSource, ticket: OwnTicket = ownTicket(), id: String = "own-1") =
        keepOwn(ticket, id, FlareKind.Photo, route) { copies++; file }

    private fun FlareSession.ownIds() = ownPosts().map { it.id }

    @Test fun aNearbyPostIsKeptForTwentyMinutes() {
        val s = session(); assertTrue(s.keep(FlareSource.Nearby))
        clock += FlareRules.NEARBY_LIFE_MS - 1; s.tick(true)
        assertEquals(listOf("own-1"), s.ownIds())
        clock += 1
        assertTrue("not shown once its time is up, even before the next tick", s.ownIds().isEmpty())
        s.tick(true)
        assertEquals(listOf(file), deleted)
    }

    @Test fun aFriendsPostIsKeptForADay() {
        val s = session(); s.keep(FlareSource.Friend)
        clock += FlareRules.FRIEND_LIFE_MS - 1; s.tick(true)
        assertEquals(listOf("own-1"), s.ownIds())
        clock += 1; s.tick(true)
        assertTrue(s.ownIds().isEmpty()); assertEquals(listOf(file), deleted)
    }

    @Test fun aPostToBothKeepsOneCopyUntilTheLaterTimeWhicheverAnswersFirst() {
        for (order in listOf(listOf(FlareSource.Nearby, FlareSource.Friend), listOf(FlareSource.Friend, FlareSource.Nearby))) {
            val s = session(); copies = 0
            val ticket = s.ownTicket()
            order.forEach { assertTrue(s.keep(it, ticket)) }
            assertEquals(1, copies)
            assertEquals(1, s.ownPosts().size)
            assertEquals(FlareRules.FRIEND_LIFE_MS, s.remaining(s.ownPosts().single()))
        }
    }

    @Test fun theTimeRunsFromThePostNotFromTheAnswer() {
        val s = session()
        val ticket = s.ownTicket()
        clock += 60_000
        s.keep(FlareSource.Nearby, ticket)
        assertEquals(FlareRules.NEARBY_LIFE_MS - 60_000, s.remaining(s.ownPosts().single()))
    }

    @Test fun yourOwnAreNeverNewAndAreNotPartOfWhatIsPassedOn() {
        val s = session(); s.keep(FlareSource.Friend)
        assertTrue(s.stories().unseen.isEmpty())
        assertEquals(listOf("own-1"), s.stories().own?.posts?.map { it.id })
        assertTrue(s.visible().isEmpty()); assertTrue(s.heldPosts().isEmpty())
        assertTrue(s.ownPosts().single().own)
        assertTrue("counted by the warning before Enhanced security deletes them", s.holdsFlares())
    }

    @Test fun switchingFlareOffDeletesThemAndTheyDoNotComeBack() {
        val s = session(); s.keep(FlareSource.Friend)
        s.switchOff()
        assertEquals(listOf(file), deleted)
        s.switchOn(true)
        assertTrue(s.ownIds().isEmpty())
    }

    @Test fun hideMeNowDeletesThem() {
        val s = session(); s.keep(FlareSource.Friend)
        s.hideMeNow()
        assertEquals(listOf(file), deleted); s.switchOn(true); assertTrue(s.ownIds().isEmpty())
    }

    @Test fun enhancedSecurityDeletesThem() {
        val s = session(); s.keep(FlareSource.Friend)
        secure = true; s.tick(true)
        assertEquals(listOf(file), deleted); secure = false; s.tick(true); assertTrue(s.ownIds().isEmpty())
    }

    @Test fun theEnhancedSecuritySwitchDeletesThemAtOnce() {
        val s = session(); s.keep(FlareSource.Friend)
        s.clearForEnhancedSecurity()
        assertEquals(listOf(file), deleted)
    }

    @Test fun nearbyMessagingGoingOffDeletesThem() {
        val s = session(); s.keep(FlareSource.Friend)
        s.tick(false)
        assertEquals(listOf(file), deleted); s.tick(true); assertTrue(s.ownIds().isEmpty())
    }

    @Test fun anAnswerThatArrivesAfterFlareWasStoppedKeepsNothing() {
        val off: List<(FlareSession) -> Unit> = listOf(
            { it.switchOff(); it.switchOn(true) }, { it.hideMeNow(); it.switchOn(true) },
            { it.clearForEnhancedSecurity(); it.tick(true) }, { it.tick(false); it.tick(true) }
        )
        for (stop in off) {
            val s = session(); copies = 0
            val ticket = s.ownTicket()
            stop(s)
            assertTrue(s.on)
            assertFalse(s.keep(FlareSource.Friend, ticket))
            assertEquals("no copy is even written", 0, copies)
        }
    }

    @Test fun nothingIsKeptWhileOffOrUnderEnhancedSecurityOrWhenTheCopyCannotBeWritten() {
        val s = session()
        val ticket = s.ownTicket()
        secure = true
        assertFalse(s.keep(FlareSource.Friend, ticket))
        secure = false
        assertFalse(s.keepOwn(ticket, "own-2", FlareKind.Photo, FlareSource.Friend) { null })
        assertTrue(s.ownIds().isEmpty())
    }

    @Test fun aRestartStartsWithNone() {
        session().keep(FlareSource.Friend)
        assertTrue("kept in memory only; the cache folder is emptied at start", session().ownPosts().isEmpty())
    }
}
