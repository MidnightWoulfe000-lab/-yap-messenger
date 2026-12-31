package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class FlareModelTest {
    private var clock = 1_000_000L
    private var elapsed = 5_000L
    private var secure = false
    private val deleted = mutableListOf<File>()
    private var saved = true // what the phone has stored for the person's choice; Flare is on by default
    private fun session(wanted: Boolean = saved) = FlareSession({ clock }, { elapsed }, { secure }, { deleted += it }, wanted, { saved = it }).apply { clipVideo = ClipVideo.Avc }
    private fun nearby(id: String, poster: String = "p1", at: Long = clock) = FlarePost(id, FlareKind.Photo, FlareSource.Nearby, "Test $poster", poster, at, File("$id.webp"))
    private fun friend(id: String, at: Long = clock) = FlarePost(id, FlareKind.Photo, FlareSource.Friend, "Test friend", "f1", at, File("$id.webp"))
    private fun draft(kind: FlareKind = FlareKind.Photo, takenAt: Long = elapsed) = FlareDraft.fromCamera(kind, File("d.webp"), takenAt)
    private val both = FlareModes(nearby = true, friends = true)

    @Test fun aPhotoTakenWithinTwoMinutesCanBePosted() {
        val s = session(); s.switchOn(true)
        elapsed = 5_000L + 119_000L
        assertEquals(PostResult.Posted, s.post(draft(takenAt = 5_000L), both))
    }

    @Test fun aPhotoOlderThanTwoMinutesIsRefusedAtPostTime() {
        val s = session(); s.switchOn(true)
        elapsed = 5_000L + 120_001L
        assertEquals(PostResult.TooOld, s.post(draft(takenAt = 5_000L), both))
    }

    @Test fun aPictureFromTheFutureIsRefused() {
        assertFalse(FlareRules.captureFresh(capturedAt = 10_000, now = 9_000))
    }

    @Test fun nearbyFlaresVanishAfterTwentyMinutesAndFriendsFlaresAfterADay() {
        val s = session(); s.switchOn(true)
        s.receive(nearby("n")); s.receive(friend("f"))
        clock += FlareRules.NEARBY_LIFE_MS - 1; s.tick(true)
        assertEquals(setOf("n", "f"), s.visible().map { it.id }.toSet())
        clock += 1; s.tick(true)
        assertEquals(listOf("f"), s.visible().map { it.id })
        assertTrue(File("n.webp") in deleted)
        clock += FlareRules.FRIEND_LIFE_MS - FlareRules.NEARBY_LIFE_MS - 1; s.tick(true)
        assertEquals(listOf("f"), s.visible().map { it.id })
    }

    @Test fun aFriendsFlareStillGoesAtTwentyFourHours() {
        val s = session(); s.switchOn(true)
        s.receive(friend("f"))
        // Flare itself switches off at 4 hours, so look at the rule directly for the full day.
        assertEquals(24 * 60 * 60_000L, FlareRules.life(FlareSource.Friend))
        assertEquals(20 * 60_000L, FlareRules.life(FlareSource.Nearby))
    }

    @Test fun twoPostsAMinuteAndNoMore() {
        val s = session(); s.switchOn(true)
        assertEquals(PostResult.Posted, s.post(draft(), both))
        clock += 10_000
        assertEquals(PostResult.Posted, s.post(draft(), both))
        clock += 10_000
        assertEquals(PostResult.TooFast, s.post(draft(), both))
        clock += 30_000 // 50 s after the first
        assertEquals(PostResult.TooFast, s.post(draft(), both))
        clock += 10_000 // exactly 60 s after the first: the window has passed
        assertEquals(PostResult.Posted, s.post(draft(), both))
    }

    @Test fun limiterAloneCountsAnyTwoInAMinute() {
        val l = PostLimiter()
        assertTrue(l.tryPost(0)); assertTrue(l.tryPost(59_999)); assertFalse(l.tryPost(59_999))
        assertTrue(l.tryPost(60_000))
    }

    @Test fun flareIsOnByDefaultAndNeverSwitchesItselfOff() {
        val s = session()
        assertFalse(s.on)
        s.tick(true)
        assertTrue("on by default once nearby messaging is on", s.on)
        s.receive(friend("f"))
        clock += 5 * 60 * 60_000L // five hours: no 4-hour auto-off any more
        s.tick(true)
        assertTrue(s.on)
    }

    @Test fun theChoiceIsSavedAndSurvivesARestart() {
        val s = session(); s.tick(true)
        s.switchOff()
        assertFalse(saved)
        val restarted = session() // a new process reads what was saved
        restarted.tick(true)
        assertFalse("still off after a restart", restarted.on)
        restarted.switchOn(true)
        assertTrue(saved)
        val again = session(); again.tick(true)
        assertTrue(again.on)
    }

    @Test fun enhancedSecurityOverridesTheChoiceWithoutChangingIt() {
        val s = session(); s.tick(true); assertTrue(s.on)
        s.receive(friend("f"))
        secure = true; s.tick(true)
        assertFalse(s.on); assertTrue("the saved choice is untouched", saved)
        assertTrue(File("f.webp") in deleted)
        secure = false; s.tick(true)
        assertTrue("back to the saved choice", s.on)
        val restarted = session(); restarted.tick(true)
        assertTrue(restarted.on)
    }

    @Test fun enhancedSecurityOnAndOffKeepsAUserOffChoiceOff() {
        val s = session(); s.tick(true); s.switchOff(); assertFalse(saved)
        secure = true; s.tick(true); assertFalse(s.on)
        secure = false; s.tick(true)
        assertFalse(s.on); assertFalse(saved)
        val restarted = session(); restarted.tick(true)
        assertFalse(restarted.on)
    }

    @Test fun flaresHiddenBySwitchingOffShowAgainIfNotExpired() {
        val s = session(); s.switchOn(true)
        s.receive(nearby("n")); s.receive(friend("f"))
        s.switchOff()
        assertTrue(s.visible().isEmpty()); assertFalse(s.receive(nearby("late")))
        clock += 21 * 60_000L; s.tick(true) // the nearby one expires while hidden
        assertTrue(File("n.webp") in deleted)
        s.switchOn(true)
        assertEquals(listOf("f"), s.visible().map { it.id })
    }

    @Test fun nearbyMessagingGoingOffPausesFlareButKeepsTheChoice() {
        val s = session(); s.tick(true)
        s.tick(false)
        assertFalse(s.on); assertTrue(saved)
        s.tick(true)
        assertTrue("resumes with nearby messaging", s.on)
    }

    @Test fun aCaptionOfEightyCharactersIsFineAndLongerIsRefused() {
        val s = session(); s.switchOn(true)
        assertEquals(CaptionCheck.Ok, FlareCaptions.check("a".repeat(80)))
        assertEquals(CaptionCheck.TooLong, FlareCaptions.check("a".repeat(81)))
        assertEquals(CaptionCheck.Empty, FlareCaptions.check("   "))
        assertEquals(PostResult.CaptionTooLong, s.post(draft(), both, "a".repeat(81)))
        assertEquals(PostResult.Posted, s.post(draft(), both, "a".repeat(80)))
    }

    @Test fun flareNeedsNearbyMessagingAndStopsWhenItGoesOff() {
        val s = session()
        assertEquals(SwitchResult.NeedsNearbyMessaging, s.switchOn(false))
        assertFalse(s.on)
        s.switchOn(true); assertTrue(s.on)
        s.tick(nearbyMessagingOn = false)
        assertFalse(s.on)
    }

    @Test fun enhancedSecurityKeepsFlareOffAndTurnsItOff() {
        val s = session()
        secure = true
        assertEquals(SwitchResult.EnhancedSecurity, s.switchOn(true))
        secure = false; s.switchOn(true); assertTrue(s.on)
        secure = true; s.tick(true)
        assertFalse(s.on)
        assertEquals(PostResult.FlareOff, s.post(draft(), both))
    }

    @Test fun nothingArrivesWhileFlareIsOff() {
        val s = session()
        assertFalse(s.receive(nearby("n")))
        assertTrue(s.visible().isEmpty())
    }

    @Test fun hidingAPosterHidesTheirFlaresAndMarksThemNotToBePassedOn() {
        val s = session(); s.switchOn(true)
        val a = nearby("a", "p1"); val b = nearby("b", "p2")
        s.receive(a); s.receive(b)
        s.hidePoster("p1")
        assertEquals(listOf("b"), s.visible().map { it.id })
        assertTrue(a.doNotPassOn); assertFalse(b.doNotPassOn)
        // A later flare from the same name is hidden as it arrives, and not passed on.
        val c = nearby("c", "p1"); s.receive(c)
        assertEquals(listOf("b"), s.visible().map { it.id })
        assertTrue(c.doNotPassOn)
    }

    @Test fun aHiddenNameComesBackWhenTheNameChanges() {
        val s = session(); s.switchOn(true)
        s.receive(nearby("a", "p1")); s.hidePoster("p1")
        clock += FlareRules.NAME_LIFE_MS - 1; s.tick(true)
        assertTrue(s.isHidden("p1"))
    }

    @Test fun hidingASingleFlareMarksItNotToBePassedOn() {
        val s = session(); s.switchOn(true)
        val a = nearby("a"); s.receive(a)
        s.hideFlare("a")
        assertTrue(a.doNotPassOn)
    }

    @Test fun switchingOffKeepsHiddenNamesUntilTheyEnd() {
        val s = session(); s.switchOn(true)
        s.hidePoster("p1"); s.switchOff(); s.switchOn(true)
        assertTrue(s.isHidden("p1"))
        clock += FlareRules.NAME_LIFE_MS; s.tick(true)
        assertFalse(s.isHidden("p1"))
    }

    @Test fun theSameFlareIsNeverHeldTwice() {
        val s = session(); s.switchOn(true)
        assertTrue(s.receive(nearby("a"))); assertFalse(s.receive(nearby("a")))
        assertEquals(1, s.visible().size)
    }

    @Test fun eachFlareIsNewUntilItHasItselfBeenLookedAt() {
        val s = session(); s.switchOn(true)
        s.receive(nearby("a")); s.receive(friend("b"))
        assertEquals(setOf("a", "b"), s.stories().unseen)
        s.markSeen("a")
        assertTrue(s.isSeen("a")); assertFalse(s.isSeen("b"))
        assertEquals(setOf("b"), s.stories().unseen)
        s.receive(nearby("c"))
        assertEquals(setOf("b", "c"), s.stories().unseen)
    }

    @Test fun seenIdsAreForgottenWhenTheirFlaresGo() {
        val s = session(); s.switchOn(true)
        fun seenOnes() { listOf(nearby("n"), friend("f"), friend("g")).forEach { s.receive(it); s.markSeen(it.id) } }
        seenOnes()
        clock += FlareRules.NEARBY_LIFE_MS; s.tick(true)
        assertFalse("expired", s.isSeen("n"))
        s.drop(setOf("f")); assertFalse("gone from the endpoint", s.isSeen("f"))
        assertTrue(s.isSeen("g"))
        s.hideMeNow(); assertFalse(s.isSeen("g"))
        s.switchOn(true); seenOnes()
        s.dropNearby(setOf("n")); assertFalse("deleted by the engine", s.isSeen("n"))
        secure = true; s.tick(true); assertFalse(s.isSeen("f"))
        s.markSeen("never held"); assertFalse(s.isSeen("never held"))
    }

    @Test fun onlyFriendsFlaresRaiseAnAlert() {
        val s = session(); s.switchOn(true)
        val raised = mutableListOf<String>()
        s.onFriendFlare = { raised += it.id }
        s.receive(nearby("n")); s.receive(friend("f"))
        assertEquals(listOf("f"), raised)
        assertTrue(FlareAlerts.due(FlareSource.Friend, foreground = false, enabled = true))
        assertFalse(FlareAlerts.due(FlareSource.Nearby, foreground = false, enabled = true))
        assertFalse(FlareAlerts.due(FlareSource.Friend, foreground = true, enabled = true))
        assertFalse(FlareAlerts.due(FlareSource.Friend, foreground = false, enabled = false))
    }

    @Test fun anAlertNeverShowsWhatWasPostedUnlessTextIsAllowed() {
        assertEquals("New flare", FlareAlerts.body(friend("f"), showText = false))
        assertEquals("Posted a photo", FlareAlerts.body(friend("f"), showText = true))
    }

    @Test fun postNeedsAModeAndFlareOn() {
        val s = session()
        assertEquals(PostResult.FlareOff, s.post(draft(), both))
        s.switchOn(true)
        assertEquals(PostResult.NothingChosen, s.post(draft(), FlareModes(false, false)))
        assertEquals(PostResult.Posted, s.post(draft(), FlareModes(true, false)))
    }

    @Test fun aClipNeedsAHardwareEncoder() {
        val s = session(); s.switchOn(true); s.clipVideo = null
        assertEquals(PostResult.ClipNotSupported, s.post(draft(FlareKind.Clip), both))
        assertEquals(PostResult.Posted, s.post(draft(FlareKind.Photo), both))
    }

    @Test fun hevcIsPreferredThenH264AndSoftwareNeverCounts() {
        val hevc = EncoderCandidate("video/hevc", true); val avc = EncoderCandidate("video/avc", true)
        assertEquals(ClipVideo.Hevc, chooseClipEncoder(listOf(avc, hevc)))
        assertEquals(ClipVideo.Avc, chooseClipEncoder(listOf(avc, EncoderCandidate("video/hevc", false))))
        assertNull(chooseClipEncoder(listOf(EncoderCandidate("video/avc", false), EncoderCandidate("video/hevc", false))))
        assertNull(chooseClipEncoder(emptyList()))
    }

    // The photo container check used by the metadata test on a phone (FlareMediaTest) is also checked here on hand-made bytes.
    private fun riff(vararg chunks: Pair<String, Int>): ByteArray {
        val body = java.io.ByteArrayOutputStream()
        body.write("WEBP".toByteArray())
        for ((name, size) in chunks) {
            body.write(name.toByteArray())
            body.write(byteArrayOf(size.toByte(), (size shr 8).toByte(), 0, 0))
            body.write(ByteArray(size + (size and 1)))
        }
        val bytes = body.toByteArray()
        return "RIFF".toByteArray() + byteArrayOf(bytes.size.toByte(), (bytes.size shr 8).toByte(), 0, 0) + bytes
    }

    @Test fun aWebpWithExifOrXmpIsFlaggedAndACleanOneIsNot() {
        assertTrue(FlareImage.hasMetadata(riff("VP8 " to 10, "EXIF" to 20)))
        assertTrue(FlareImage.hasMetadata(riff("VP8 " to 10, "XMP " to 4)))
        assertFalse(FlareImage.hasMetadata(riff("VP8 " to 11)))
    }

    @Test fun aJpegWithAnExifSegmentIsFlagged() {
        val exif = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE1.toByte(), 0, 8, 'E'.code.toByte(), 'x'.code.toByte(), 'i'.code.toByte(), 'f'.code.toByte(), 0, 0)
        val clean = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xDA.toByte(), 0, 2, 0, 0)
        assertTrue(FlareImage.hasMetadata(exif)); assertFalse(FlareImage.hasMetadata(clean))
    }
}

class FlareFriendsTest {
    @Test fun friendsFlaresFollowTheChoiceAndEnhancedSecurityOnly() {
        assertTrue(FlareFriendsPolicy.allowed(wanted = true, enhanced = false))
        assertFalse(FlareFriendsPolicy.allowed(wanted = true, enhanced = true))
        assertFalse(FlareFriendsPolicy.allowed(wanted = false, enhanced = false))
    }

    @Test fun theFirstAnswerShowsAgainWhatAnEarlierSwitchOffHidAndNothingElse() {
        assertEquals(FlarePolicyCall(true, showAgain = true), FlareFriendsPolicy.next(null, wanted = true, enhanced = false))
        assertEquals(FlarePolicyCall(false), FlareFriendsPolicy.next(null, wanted = false, enhanced = false))
        assertNull(FlareFriendsPolicy.next(true, wanted = true, enhanced = false))
    }

    @Test fun switchingOffCancelsSendsAndHidesWhileEnhancedSecurityDeletes() {
        assertEquals(FlarePolicyCall(false, cancelSends = true, hideHeld = true), FlareFriendsPolicy.next(true, wanted = false, enhanced = false))
        assertEquals(FlarePolicyCall(false, cancelSends = true, deleteHeld = true), FlareFriendsPolicy.next(true, wanted = true, enhanced = true))
        assertEquals(FlarePolicyCall(true, showAgain = true), FlareFriendsPolicy.next(false, wanted = true, enhanced = false))
    }

    @Test fun onlyFlaresWithinTheFriendsLimitsAreSentToFriends() {
        assertEquals("image/webp", FlareFriendsLimits.mimeFor(FlareKind.Photo, 102_400))
        assertNull(FlareFriendsLimits.mimeFor(FlareKind.Photo, 102_401))
        assertEquals("video/mp4", FlareFriendsLimits.mimeFor(FlareKind.Clip, 256_000))
        assertNull(FlareFriendsLimits.mimeFor(FlareKind.Clip, 256_001))
        assertNull(FlareFriendsLimits.mimeFor(FlareKind.Photo, 0))
    }

    @Test fun theHeldListLeavesOutHiddenAndUnfinishedFlares() {
        val view = org.json.JSONObject("""{"flares":{"items":[
            {"id":"a","own":false,"kind":1,"mime":"image/webp","contact":"c1","posted":5,"hidden":false,"ready":true},
            {"id":"b","own":false,"kind":1,"mime":"image/webp","contact":"c1","posted":6,"hidden":true,"ready":true},
            {"id":"c","own":false,"kind":3,"mime":"video/mp4","contact":"c2","posted":7,"hidden":false,"ready":false},
            {"id":"d","own":true,"kind":3,"mime":"video/mp4","contact":"flare.own","posted":8,"hidden":false,"ready":true}]}}""")
        val held = FlareFriendsView.held(view)
        assertEquals(listOf("a", "d"), held.map { it.id })
        assertEquals(FlareKind.Clip, held.last().kind)
        assertTrue(held.last().own)
    }

    @Test fun droppingAFriendsFlareDeletesItsFileAndLeavesNearbyOnesAlone() {
        val deleted = mutableListOf<File>()
        val s = FlareSession({ 1_000_000L }, { 5_000L }, { false }, { deleted += it }, true).apply { switchOn(true) }
        s.receive(FlarePost("f", FlareKind.Photo, FlareSource.Friend, "A", "c1", 1_000_000L, File("f.webp")))
        s.receive(FlarePost("n", FlareKind.Photo, FlareSource.Nearby, "T", "t", 1_000_000L, File("n.webp")))
        s.drop(setOf("f", "n"))
        assertEquals(listOf("n"), s.heldPosts().map { it.id })
        assertEquals(listOf(File("f.webp")), deleted)
    }
}
