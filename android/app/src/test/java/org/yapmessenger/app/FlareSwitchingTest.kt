package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** What "Hide me now", Enhanced security and the Flare switch ask of the friends side and the nearby host (flare engine spec 1.9). */
class FlareSwitchingTest {
    private var clock = 1_000_000L
    private var secure = false
    private var wanted = true
    private var heldUntil = 0L
    private val deleted = mutableListOf<File>()
    private val lane = FlareLane().apply { start(FlareSwitches(flareOn = true, enhanced = false, nearbyOn = true, internetOn = true), null); takeControl() }
    private var allowed: Boolean? = true
    private var enhancedLast = false

    private fun session() = FlareSession({ clock }, { clock }, { secure }, { deleted += it }, wanted, { wanted = it }, heldUntil, { heldUntil = it })
        .apply { clipVideo = ClipVideo.Avc }

    /** As SecureModel.flareFriendsPolicy does. */
    private fun tell(s: FlareSession): FlarePolicyCall? {
        lane.change { it.copy(flareOn = s.wantsOn(), enhanced = secure) }
        val call = FlareFriendsPolicy.next(allowed, s.wantsOn(), secure, enhancedLast) ?: return null
        allowed = call.allowed; enhancedLast = secure
        return call
    }
    private fun flags() = lane.takeControl().single { it.json.getString("type") == "settings" }.json.getInt("flags")
    private fun nearby(id: String) = FlarePost(id, FlareKind.Photo, FlareSource.Nearby, "Test", "p1", clock, File("$id.webp"))
    private fun friend(id: String) = FlarePost(id, FlareKind.Photo, FlareSource.Friend, "Test friend", "f1", clock, File("$id.webp"))

    @Test fun hideMeNowClearsBothSidesAndLeavesFlareOff() {
        val s = session(); s.tick(true); s.receive(nearby("n")); s.receive(friend("f")); s.hidePoster("p2")
        s.hideMeNow()
        assertTrue(lane.hideMeNow())
        assertEquals(FlareFlags.HIDE_ME_NOW, flags())
        assertEquals(FlarePolicyCall(false, cancelSends = true, deleteHeld = true), FlareFriendsPolicy.hideMeNow)
        assertFalse(wanted); assertFalse(s.on); assertFalse(s.holdsFlares()); assertFalse(s.isHidden("p2"))
        assertTrue(s.heldPosts().isEmpty())
        assertEquals(setOf(File("n.webp"), File("f.webp")), deleted.toSet())
        s.tick(true)
        assertFalse("off until the person turns it on", s.on)
        assertEquals(SwitchResult.On, s.switchOn(true))
    }

    @Test fun anOrdinarySwitchOffHidesAndSwitchingOnShowsAgain() {
        val s = session(); s.tick(true); s.receive(friend("f"))
        s.switchOff()
        assertEquals(FlarePolicyCall(false, cancelSends = true, hideHeld = true), tell(s))
        assertEquals(FlareFlags.CLEAR_NEARBY or FlareFlags.CANCEL_FRIENDS_SENDS or FlareFlags.HIDE_FRIENDS or FlareFlags.NEW_SESSION, flags())
        assertTrue("still stored, so Enhanced security would delete it", s.holdsFlares())
        assertTrue(deleted.isEmpty())
        s.switchOn(true)
        assertEquals(FlarePolicyCall(true, showAgain = true), tell(s))
        assertEquals(0, flags())
    }

    @Test fun enhancedOnDeletesAndOffReturnsToTheStoredChoiceWithoutChangingIt() {
        val s = session(); s.tick(true); s.receive(friend("f"))
        secure = true; s.clearForEnhancedSecurity(); s.tick(true)
        assertEquals(FlareFriendsPolicy.hideMeNow, tell(s))
        assertEquals(FlareFlags.HIDE_ME_NOW, flags())
        assertTrue(wanted); assertFalse(s.on); assertFalse(s.holdsFlares())
        secure = false; s.tick(true)
        assertTrue(s.on)
        assertEquals(FlarePolicyCall(true, showAgain = true), tell(s))
        assertEquals(0, flags())
    }

    @Test fun enhancedStillDeletesWhatAnEarlierSwitchOffHid() {
        val s = session(); s.tick(true); s.switchOff(); tell(s); flags()
        secure = true
        assertEquals(FlareFriendsPolicy.hideMeNow, tell(s))
        assertEquals(FlareFlags.HIDE_ME_NOW, flags())
        assertNull("told once", tell(s))
        secure = false
        assertNull("the stored choice is off, so nothing changes", tell(s))
        s.tick(true)
        assertFalse(s.on)
    }

    @Test fun startingWithEnhancedOnDeletesAgain() {
        assertEquals(FlareFriendsPolicy.hideMeNow, FlareFriendsPolicy.next(null, wanted = true, enhanced = true))
    }

    @Test fun flaresAreCountedAsHeldUntilTheyWouldHaveExpired() {
        val s = session(); s.tick(true)
        assertFalse(s.holdsFlares())
        s.post(FlareDraft.fromCamera(FlareKind.Photo, File("d.webp"), clock), FlareModes(nearby = true, friends = false))
        assertTrue(s.holdsFlares())
        clock += FlareRules.NEARBY_LIFE_MS
        assertFalse(s.holdsFlares())
        s.post(FlareDraft.fromCamera(FlareKind.Photo, File("d.webp"), clock), FlareModes(nearby = false, friends = true))
        clock += FlareRules.FRIEND_LIFE_MS - 1
        assertTrue("after a restart too", session().holdsFlares())
        clock += 1
        assertFalse(session().holdsFlares())
    }
}
