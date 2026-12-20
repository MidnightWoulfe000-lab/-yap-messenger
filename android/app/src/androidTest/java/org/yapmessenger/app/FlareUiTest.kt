package org.yapmessenger.app

import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/** The Flare tab, viewer, hide, notice and switch, fed by made-up flares. Nothing is sent or received. */
@RunWith(AndroidJUnit4::class)
class FlareUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private var secure = false
    private fun session(wanted: Boolean = false) = FlareSession(enhancedSecurity = { secure }, wantedInitially = wanted, saveChoice = { FlarePrefs.setWanted(context, it) }).apply { clipVideo = ClipVideo.Avc }

    private fun post(id: String, source: FlareSource, name: String, poster: String, kind: FlareKind = FlareKind.Photo): FlarePost {
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(id.hashCode().and(3))) }
        return FlarePost(id, kind, source, name, poster, System.currentTimeMillis(), file)
    }

    @Before fun fresh() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().apply()
        FlareFiles.clear(context)
        secure = false
    }

    private fun show(s: FlareSession, mesh: Boolean = true, replyable: (FlarePost) -> Boolean = { true }, reply: (FlarePost) -> Unit = {}) {
        compose.setContent { YapTheme { FlareScreen(s, mesh, replyable, back = {}, openChat = reply) } }
    }

    private fun dismissNotice() { compose.onNodeWithTag("flare-notice-ok").performClick() }

    @Test fun theFirstUseNoticeShowsOnceWithTheApprovedWords() {
        show(session())
        compose.onNodeWithText(FlareNoticeText).assertIsDisplayed()
        assertEquals("Anyone nearby can post. You may see things you don't like. Yap can't stop that.", FlareNoticeText)
        dismissNotice()
        compose.onNodeWithTag("flare-notice").assertDoesNotExist()
        assertTrue(FlarePrefs.noticeSeen(context))
    }

    @Test fun theNoticeDoesNotComeBackOnceSeen() {
        FlarePrefs.setNoticeSeen(context)
        show(session())
        compose.onNodeWithTag("flare-notice").assertDoesNotExist()
    }

    @Test fun theSwitchTurnsFlareOnAndOff() {
        FlarePrefs.setNoticeSeen(context)
        val s = session()
        show(s)
        compose.onNodeWithTag("flare-post-button").assertDoesNotExist()
        compose.onNodeWithTag("flare-switch").performClick()
        compose.waitForIdle()
        assertTrue(s.on)
        compose.onNodeWithTag("flare-post-button").assertIsDisplayed()
        compose.onNodeWithTag("flare-switch").performClick()
        compose.waitForIdle()
        assertFalse(s.on)
        compose.onNodeWithTag("flare-post-button").assertDoesNotExist()
    }

    @Test fun flareIsOnByDefaultAndTheSwitchSavesTheChoice() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(wanted = true)
        show(s)
        compose.waitUntil(5000) { s.on }
        compose.onNodeWithTag("flare-post-button").assertIsDisplayed()
        compose.onNodeWithTag("flare-switch").performClick()
        compose.waitForIdle()
        assertFalse(s.on)
        assertFalse("the off choice is saved for the next start", FlarePrefs.wanted(context))
    }

    @Test fun aCaptionCanBeTypedButNotPastEightyCharactersAndOnlyOnPhotos() {
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(2)) }
        var sent: Triple<FlareModes, String, Float>? = null
        compose.setContent { YapTheme { FlarePostSheet(FlareDraft.fromCamera(FlareKind.Photo, file, 0), { m, c, p -> sent = Triple(m, c, p) }, {}) } }
        compose.onNodeWithTag("flare-caption").performTextInput("x".repeat(100))
        compose.onNodeWithTag("flare-caption-up").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        assertEquals(FlareCaptions.MAX_CHARS, sent!!.second.length)
        assertTrue(sent!!.third < 0.85f)
    }

    @Test fun aClipHasNoCaptionField() {
        val file = FlareFiles.newFile(context, "mp4").also { it.writeBytes(ByteArray(8)) }
        compose.setContent { YapTheme { FlarePostSheet(FlareDraft.fromCamera(FlareKind.Clip, file, 0), { _, _, _ -> }, {}) } }
        compose.onNodeWithTag("flare-caption").assertDoesNotExist()
    }

    @Test fun theSwitchNeedsNearbyMessaging() {
        FlarePrefs.setNoticeSeen(context)
        val s = session()
        show(s, mesh = false)
        compose.onNodeWithTag("flare-switch").assertIsNotEnabled()
        assertFalse(s.on)
        compose.onNodeWithText("Needs nearby messaging", substring = true).assertIsDisplayed()
    }

    @Test fun enhancedSecurityHidesPostingAndKeepsFlareOff() {
        FlarePrefs.setNoticeSeen(context)
        secure = true
        val s = session()
        show(s)
        compose.onNodeWithTag("flare-switch").assertIsNotEnabled()
        compose.onNodeWithTag("flare-post-button").assertDoesNotExist()
        assertFalse(s.on)
    }

    @Test fun aFlareShowsInTheFeedAndOpensFullScreen() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        val p = post("a1", FlareSource.Nearby, "Test Heron", "h1")
        s.receive(p)
        show(s)
        compose.onNodeWithTag("flare-card-a1").assertIsDisplayed()
        compose.onNodeWithText("Test Heron").assertIsDisplayed()
        compose.onNodeWithTag("flare-card-a1").performClick()
        compose.onNodeWithTag("flare-viewer").assertIsDisplayed()
        compose.onNodeWithTag("flare-save").assertIsDisplayed()
        compose.onNodeWithTag("flare-reply").assertDoesNotExist()
        compose.onNodeWithTag("flare-viewer-close").performClick()
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
    }

    @Test fun hidingAPosterRemovesTheirFlaresAndMarksThemNotToBePassedOn() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        val a = post("a1", FlareSource.Nearby, "Test Heron", "h1"); val b = post("a2", FlareSource.Nearby, "Test Heron", "h1"); val c = post("a3", FlareSource.Nearby, "Test Otter", "o1")
        listOf(a, b, c).forEach { s.receive(it) }
        show(s)
        compose.onNodeWithTag("flare-feed").performScrollToNode(hasTestTag("flare-card-a1")); compose.onNodeWithTag("flare-card-a1").performClick()
        compose.onNodeWithTag("flare-hide-poster").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        compose.onNodeWithTag("flare-card-a1").assertDoesNotExist()
        compose.onNodeWithTag("flare-card-a2").assertDoesNotExist()
        compose.onNodeWithTag("flare-card-a3").assertIsDisplayed()
        assertTrue(a.doNotPassOn && b.doNotPassOn); assertFalse(c.doNotPassOn)
    }

    @Test fun aFriendsFlareOffersReplyAndNotHide() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        s.receive(post("f1", FlareSource.Friend, "Test friend", "test-friend"))
        var replied: FlarePost? = null
        show(s, reply = { replied = it })
        compose.onNodeWithTag("flare-card-f1").performClick()
        compose.onNodeWithTag("flare-hide-poster").assertDoesNotExist()
        compose.onNodeWithTag("flare-reply").performClick()
        assertEquals("f1", replied?.id)
    }

    @Test fun replyIsMissingWhenTheFriendIsNotAContactHere() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        s.receive(post("f1", FlareSource.Friend, "Test friend", "test-friend"))
        show(s, replyable = { false })
        compose.onNodeWithTag("flare-card-f1").performClick()
        compose.onNodeWithTag("flare-reply").assertDoesNotExist()
    }

    @Test fun aClipThatCannotBePlayedSaysSo() {
        FlarePrefs.setNoticeSeen(context)
        val s = session(); s.switchOn(true)
        s.receive(post("c1", FlareSource.Nearby, "Test Lynx", "l1", FlareKind.Clip))
        show(s)
        compose.onNodeWithTag("flare-card-c1").performClick()
        compose.onNodeWithTag("flare-cant-play").assertIsDisplayed()
    }

    @Test fun postingOffersEveryoneNearbyYourFriendsOrBoth() {
        var chosen: FlareModes? = null
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(1)) }
        compose.setContent { YapTheme { FlarePostSheet(FlareDraft.fromCamera(FlareKind.Photo, file, 0), { modes, _, _ -> chosen = modes }, {}) } }
        compose.onNodeWithText("Everyone nearby").assertIsDisplayed()
        compose.onNodeWithText("Your friends").assertIsDisplayed()
        compose.onNodeWithTag("flare-mode-nearby").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        assertEquals(FlareModes(nearby = true, friends = true), chosen)
        compose.onNodeWithTag("flare-mode-friends").performClick()
        compose.onNodeWithTag("flare-mode-nearby").performClick()
        compose.onNodeWithTag("flare-post").assertIsNotEnabled()
    }

    @Test fun theTabShowsADotOnlyWhenThereIsSomethingNew() {
        var dot by mutableStateOf(true)
        compose.setContent { YapTheme { ChatsScreen(chats = emptyList(), preview = false, open = {}, newChat = {}, flareShown = true, flareDot = dot) } }
        compose.onNodeWithTag("flare-dot").assertIsDisplayed()
        compose.onNodeWithContentDescription("Flare, new flares").assertIsDisplayed()
        compose.runOnIdle { dot = false }
        compose.onNodeWithTag("flare-dot").assertDoesNotExist()
        compose.onNodeWithContentDescription("Flare").assertIsDisplayed()
    }

    @Test fun theTabIsNotThereWhenFlareIsNotShown() {
        compose.setContent { YapTheme { ChatsScreen(chats = emptyList(), preview = false, open = {}, newChat = {}) } }
        compose.onNodeWithContentDescription("Flare").assertDoesNotExist()
    }
}
