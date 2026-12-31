package org.yapmessenger.app

import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.launch
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The Flare row on Chats, the viewer, the camera-to-post path, the Flare page and the notice, fed by made-up flares. Nothing is
 * sent or received. The session has its own clock, and the five seconds a photo takes are passed on the test's clock.
 */
@RunWith(AndroidJUnit4::class)
class FlareUiTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private var secure = false
    private var clock = System.currentTimeMillis()
    private fun session(on: Boolean = true) = FlareSession(now = { clock }, enhancedSecurity = { secure }, wantedInitially = false,
        saveChoice = { FlarePrefs.setWanted(context, it) }).apply { clipVideo = ClipVideo.Avc; if (on) switchOn(true) }

    private val maya = ChatSummary("secure:maya", "Maya", "See you there.")
    private val ravi = ChatSummary("secure:ravi", "Ravi", "On my way.")

    private fun post(id: String, source: FlareSource, name: String, poster: String, kind: FlareKind = FlareKind.Photo, age: Long = 0): FlarePost {
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(id.hashCode().and(3))) }
        return FlarePost(id, kind, source, name, poster, clock - age, file)
    }
    private fun friend(id: String, who: String = "maya", age: Long = 0) = post(id, FlareSource.Friend, who.replaceFirstChar { it.uppercase() }, who, age = age)
    private fun stranger(id: String) = post(id, FlareSource.Nearby, "Test Heron", "h1")

    @Before fun fresh() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().apply()
        FlarePrefs.setNoticeSeen(context)
        FlareFiles.clear(context)
        secure = false
    }

    private val ui = FlareUi()
    private var pages = 0
    private var replied: FlarePost? = null
    private var friendsAnswer: String? = null
    private var nearbyAnswer: String? = null

    /** Chats with the Flare row and everything Flare draws over it, put together as the app does it. */
    private fun chats(s: FlareSession, contacts: List<ChatSummary> = listOf(maya, ravi), meshEnabled: Boolean = true) {
        compose.setContent { YapTheme {
            val snackbar = remember { SnackbarHostState() }
            val scope = rememberCoroutineScope()
            Box {
                ChatsScreen(chats = contacts, preview = false, open = {}, newChat = {}, myName = "Sam", snackbar = snackbar,
                    flare = flareRow(context, s, ui) { pages++ })
                FlareOverlays(
                    ui = ui, session = s, meshEnabled = meshEnabled,
                    friendChat = { id -> contacts.firstOrNull { it.id == "secure:$id" } },
                    reply = { replied = it },
                    say = { scope.launch { snackbar.currentSnackbarData?.dismiss(); snackbar.showSnackbar(it) } },
                    myAvatar = { size -> YapAvatar("Sam", size = size) },
                    postToFriends = { _, _, done -> done(friendsAnswer) },
                    postNearby = { _, _, _, done -> done(nearbyAnswer) },
                    camera = { _, taken, _ ->
                        val file = FlareFiles.newFile(context, "jpg").also { it.writeBytes(FlareFakeFeed.art(1)) }
                        Box { androidx.compose.material3.TextButton(onClick = { taken(FlareDraft.fromCamera(FlareKind.Photo, file, SystemClock.elapsedRealtime())) }) { androidx.compose.material3.Text("Fake shutter") } }
                    }
                )
            }
        } }
    }

    private fun shows(tag: String) = compose.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
    private fun media() = compose.onNodeWithTag("flare-media").fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single()
    private fun act(label: String) {
        val action = compose.onNodeWithTag("flare-media").fetchSemanticsNode().config[SemanticsActions.CustomActions].single { it.label == label }
        compose.runOnUiThread { action.action() }
    }
    private fun progress() = compose.onNodeWithTag("flare-bars").fetchSemanticsNode().config[FlareProgress]

    /** Runs the test's clock by hand until [ready]; a picture is decoded off the main thread, so it takes real time too. */
    private fun frames(ready: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + 10_000
        while (!ready()) {
            check(SystemClock.uptimeMillis() < end) { "Timed out" }
            compose.mainClock.advanceTimeByFrame()
            Thread.sleep(5)
        }
    }
    private fun pictureShown() = frames { shows("flare-picture") }

    // ---- The row.

    @Test fun theRowIsHiddenWhenFlareIsOffForAnyReason() {
        val s = session()
        s.receive(friend("f1"))
        chats(s)
        compose.onNodeWithTag("flare-row").assertIsDisplayed()
        compose.runOnUiThread { s.switchOff() }
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
        compose.runOnUiThread { s.switchOn(true) }
        compose.onNodeWithTag("flare-row").assertIsDisplayed()
        compose.runOnUiThread { secure = true; s.tick(true) }
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
        compose.runOnUiThread { secure = false; s.switchOn(true); s.tick(false) }
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
    }

    @Test fun thereIsNoRowWhereFlareIsNotShown() {
        compose.setContent { YapTheme { ChatsScreen(chats = emptyList(), preview = false, open = {}, newChat = {}) } }
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
        compose.onNodeWithContentDescription("Flare").assertDoesNotExist()
    }

    @Test fun theRowMakesWayForASearch() {
        chats(session())
        compose.onNodeWithTag("flare-row").assertIsDisplayed()
        compose.onNode(hasSetTextAction()).performTextInput("May")
        compose.onNodeWithTag("flare-row").assertDoesNotExist()
    }

    @Test fun nothingOfAStrangerIsShownOnChats() {
        val s = session()
        var decoded = 0
        val guard = object : FlareMediaGuard {
            override fun picture(post: FlarePost, maxEdge: Int, done: (android.graphics.Bitmap?) -> Unit) { decoded++; done(null) }
            override fun reject(post: FlarePost) {}
            override fun hideFlare(post: FlarePost) {}
            override fun hidePoster(posterId: String) {}
        }
        listOf("n1", "n2", "n3").forEach { s.receive(stranger(it).also { p -> p.guard = guard }) }
        chats(s)
        compose.onNodeWithContentDescription("Nearby, 3 flares, 3 new").assertIsDisplayed()
        compose.onNodeWithText("Heron", substring = true, useUnmergedTree = true).assertDoesNotExist()
        compose.onNodeWithContentDescription("Heron", substring = true, useUnmergedTree = true).assertDoesNotExist()
        assertEquals("no stranger's picture is decoded for Chats", 0, decoded)
        assertTrue(shows("flare-story-nearby-new"))
    }

    @Test fun tappingAFriendOpensTheViewerAndTurnsTheRingGrey() {
        val s = session()
        s.receive(friend("f1"))
        chats(s)
        compose.onNodeWithContentDescription("Maya, 1 new flare").assertIsDisplayed()
        assertTrue(shows("flare-story-maya-new"))
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.onNodeWithTag("flare-viewer").assertIsDisplayed()
        compose.waitUntil(10_000) { s.isSeen("f1") }
        compose.onNodeWithTag("flare-viewer-close").performClick()
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        compose.onNodeWithContentDescription("Maya, flares, all seen").assertIsDisplayed()
        assertTrue(shows("flare-story-maya-seen"))
    }

    @Test fun flaresAreSeenOneAtATimeAsTheyAreShown() {
        val s = session()
        s.receive(friend("f1", age = 2000)); s.receive(friend("f2", age = 1000))
        chats(s)
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.waitUntil(10_000) { s.isSeen("f1") }
        assertFalse(s.isSeen("f2"))
    }

    // ---- The viewer.

    private fun twoFromMaya(): FlareSession {
        val s = session()
        s.receive(friend("f1", age = 2000)); s.receive(friend("f2", age = 1000)); s.receive(friend("r1", "ravi", age = 5000))
        chats(s)
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.mainClock.autoAdvance = false
        pictureShown()
        return s
    }
    private fun onFrom(description: String) = frames { media() == description }

    @Test fun theRightHalfGoesOnAndTheLeftHalfGoesBack() {
        twoFromMaya()
        assertEquals("Photo 1 of 2 from Maya", media())
        compose.onNodeWithTag("flare-media").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.8f, centerY)) }
        onFrom("Photo 2 of 2 from Maya")
        compose.onNodeWithTag("flare-media").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.2f, centerY)) }
        onFrom("Photo 1 of 2 from Maya")
        compose.onNodeWithTag("flare-media").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.8f, centerY)) }
        onFrom("Photo 2 of 2 from Maya")
        pictureShown()
        compose.onNodeWithTag("flare-media").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.8f, centerY)) }
        onFrom("Photo 1 of 1 from Ravi")
        pictureShown()
        compose.onNodeWithTag("flare-media").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.8f, centerY)) }
        frames { !shows("flare-viewer") }
    }

    @Test fun aPhotoMovesOnAfterFiveSecondsAndTheLastOneCloses() {
        val s = twoFromMaya()
        compose.mainClock.advanceTimeBy(FlarePhotoMs - 1500)
        assertEquals("Photo 1 of 2 from Maya", media())
        compose.mainClock.advanceTimeBy(2500)
        onFrom("Photo 2 of 2 from Maya")
        pictureShown()
        compose.mainClock.advanceTimeBy(FlarePhotoMs + 1000)
        onFrom("Photo 1 of 1 from Ravi")
        pictureShown()
        compose.mainClock.advanceTimeBy(FlarePhotoMs + 1000)
        frames { !shows("flare-viewer") }
        assertTrue(s.isSeen("f1") && s.isSeen("f2") && s.isSeen("r1"))
    }

    @Test fun holdingPausesAndLettingGoDoesNotSkip() {
        twoFromMaya()
        compose.onNodeWithTag("flare-media").performTouchInput { down(androidx.compose.ui.geometry.Offset(width * 0.8f, centerY)) }
        compose.mainClock.advanceTimeBy(FlarePhotoMs * 2)
        assertEquals("Photo 1 of 2 from Maya", media())
        compose.onNodeWithTag("flare-media").performTouchInput { up() }
        compose.mainClock.advanceTimeBy(1000)
        assertEquals("Photo 1 of 2 from Maya", media())
    }

    @Test fun aScreenReaderCanPausePlayAndMove() {
        twoFromMaya()
        act("Pause")
        compose.mainClock.advanceTimeBy(FlarePhotoMs * 2)
        assertEquals("Photo 1 of 2 from Maya", media())
        act("Play")
        compose.mainClock.advanceTimeBy(100)
        act("Next")
        onFrom("Photo 2 of 2 from Maya")
        act("Previous")
        onFrom("Photo 1 of 2 from Maya")
    }

    @Test fun aMenuPausesAndTheBarMovesInStepsWithMotionOff() {
        twoFromMaya()
        compose.mainClock.advanceTimeBy(1600)
        // The test runner turns Android's animations off, so the bar is at a whole second.
        assertEquals(0.2f, progress(), 0.001f)
        compose.onNodeWithTag("flare-viewer-menu").performClick()
        compose.mainClock.advanceTimeBy(FlarePhotoMs * 2)
        assertEquals("Photo 1 of 2 from Maya", media())
        compose.onNodeWithTag("flare-save").assertExists()
    }

    @Test fun nothingMovesByItselfWhileAScreenReaderIsExploring() {
        val s = session()
        s.receive(friend("f1", age = 2000)); s.receive(friend("f2", age = 1000))
        var moves = 0
        compose.mainClock.autoAdvance = false
        compose.setContent { YapTheme {
            FlareViewer(s, s.stories(), FlareSequence.open(s.stories(), friendStoryKey("maya"))!!, move = { moves++ }, name = { "Maya" }, avatar = {},
                canReply = { true }, reply = {}, save = { "" }, hidePoster = {}, touchExploration = true)
        } }
        pictureShown()
        compose.mainClock.advanceTimeBy(FlarePhotoMs * 3)
        assertEquals(0, moves)
    }

    @Test fun aFlareThatGoesWhileWatchedGivesWayToTheNextAndTheLastOneCloses() {
        val s = twoFromMaya()
        compose.runOnUiThread { s.drop(setOf("f1")) }
        frames { media() == "Photo 1 of 1 from Maya" }
        compose.runOnUiThread { s.drop(setOf("f2")) }
        frames { media() == "Photo 1 of 1 from Ravi" }
        compose.runOnUiThread { s.drop(setOf("r1")) }
        frames { !shows("flare-viewer") }
    }

    @Test fun replyIsThereForAFriendAndNotForSomeoneNearby() {
        val s = session()
        s.receive(friend("f1")); s.receive(stranger("n1"))
        chats(s)
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.onNodeWithText("Reply to Maya").assertIsDisplayed()
        compose.onNodeWithTag("flare-viewer-menu").performClick()
        compose.onNodeWithTag("flare-save").assertIsDisplayed()
        compose.onNodeWithTag("flare-hide-poster").assertDoesNotExist()
        // Back closes the menu first.
        InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
        compose.waitUntil(5_000) { !shows("flare-save") }
        compose.onNodeWithTag("flare-reply").performClick()
        assertEquals("f1", replied?.id)
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        compose.onNodeWithTag("flare-story-nearby").performClick()
        compose.onNodeWithTag("flare-viewer-name").assertTextEquals("Test Heron")
        compose.onNodeWithTag("flare-reply").assertDoesNotExist()
        compose.onNodeWithTag("flare-viewer-menu").performClick()
        compose.onNodeWithTag("flare-hide-poster").assertIsDisplayed()
    }

    @Test fun replyIsMissingWhenTheFriendIsNotAContactHere() {
        val s = session()
        s.receive(friend("f1"))
        chats(s, contacts = emptyList())
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.onNodeWithTag("flare-viewer").assertIsDisplayed()
        compose.onNodeWithTag("flare-reply").assertDoesNotExist()
    }

    @Test fun hidingAPosterClosesTheViewerAndMarksTheirFlaresNotToBePassedOn() {
        val s = session()
        val a = stranger("a1"); val b = stranger("a2"); val c = post("a3", FlareSource.Nearby, "Test Otter", "o1")
        listOf(a, b, c).forEach { s.receive(it) }
        chats(s)
        compose.onNodeWithTag("flare-story-nearby").performClick()
        compose.onNodeWithTag("flare-viewer-menu").performClick()
        compose.onNodeWithTag("flare-hide-poster").performClick()
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        val hidden = listOf(a, b, c).filter { it.doNotPassOn }.map { it.posterId }.toSet()
        assertEquals(1, hidden.size)
        assertTrue(s.visible().none { it.posterId in hidden })
    }

    @Test fun backAndCloseLeaveTheViewer() {
        val s = session()
        s.receive(friend("f1"))
        chats(s)
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
    }

    @Test fun aClipThatCannotBePlayedSaysSo() {
        val s = session()
        s.receive(post("c1", FlareSource.Nearby, "Test Lynx", "l1", FlareKind.Clip))
        chats(s)
        compose.onNodeWithTag("flare-story-nearby").performClick()
        compose.waitUntil(10_000) { shows("flare-cant-play") }
    }

    // ---- Notifications and the notice.

    @Test fun aNotificationOpensTheViewerOnWhatIsNewFromFriends() {
        val s = session()
        s.receive(stranger("n1")); s.receive(friend("f1"))
        chats(s)
        compose.runOnUiThread { ui.openFriends = true }
        compose.waitUntil(10_000) { shows("flare-viewer") }
        compose.onNodeWithTag("flare-viewer-name").assertTextEquals("Maya")
    }

    @Test fun aNotificationWithNothingNewStaysOnChats() {
        val s = session()
        s.receive(friend("f1")); s.markSeen("f1")
        compose.mainClock.autoAdvance = false
        chats(s)
        compose.runOnUiThread { ui.openFriends = true }
        compose.mainClock.advanceTimeBy(6_000)
        frames { !ui.openFriends }
        assertFalse(shows("flare-viewer"))
    }

    @Test fun theNoticeIsReadBeforeTheFirstFlareAndTheFirstPicture() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        val s = session()
        s.receive(friend("f1"))
        chats(s)
        compose.onNodeWithTag("flare-notice").assertDoesNotExist()
        compose.onNodeWithTag("flare-story-maya").performClick()
        compose.onNodeWithText(FlareNoticeText).assertIsDisplayed()
        assertEquals("Anyone nearby can post. You may see things you don't like. Yap can't stop that.", FlareNoticeText)
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        compose.onNodeWithTag("flare-notice-ok").performClick()
        compose.onNodeWithTag("flare-viewer").assertIsDisplayed()
        assertTrue(FlarePrefs.noticeSeen(context))
    }

    @Test fun theNoticeComesBeforeTheCameraToo() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        chats(session())
        compose.onNodeWithTag("flare-story-own").performClick()
        compose.onNodeWithText("Fake shutter").assertDoesNotExist()
        compose.onNodeWithTag("flare-notice-ok").performClick()
        compose.onNodeWithText("Fake shutter").assertIsDisplayed()
    }

    // ---- Your own.

    private fun postOne() {
        compose.onNodeWithText("Fake shutter").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        compose.waitUntil(15_000) { !shows("flare-post-sheet") }
    }

    @Test fun yourOwnFlareIsThereToWatchAfterPosting() {
        val s = session()
        chats(s)
        compose.onNodeWithContentDescription("Your flare, take a photo or clip").assertIsDisplayed()
        compose.onNodeWithTag("flare-story-add").assertDoesNotExist()
        compose.onNodeWithTag("flare-story-own").performClick()
        postOne()
        compose.waitUntil(10_000) { s.ownPosts().size == 1 }
        compose.onNodeWithText("Sent to your friends.").assertIsDisplayed()
        compose.onNodeWithContentDescription("Your flare, watch your 1 flare").assertIsDisplayed()
        compose.onNodeWithTag("flare-story-add").assertIsDisplayed().assertWidthIsAtLeast(androidx.compose.ui.unit.Dp(48f)).assertHeightIsAtLeast(androidx.compose.ui.unit.Dp(48f))
        compose.onNodeWithTag("flare-story-own").performClick()
        compose.onNodeWithTag("flare-viewer-name").assertTextEquals("Your flare")
        compose.onNodeWithTag("flare-reply").assertDoesNotExist()
        compose.onNodeWithTag("flare-viewer-menu").performClick()
        compose.onNodeWithTag("flare-hide-poster").assertDoesNotExist()
        compose.runOnUiThread { s.switchOff() }
        compose.onNodeWithTag("flare-viewer").assertDoesNotExist()
        assertTrue(s.ownPosts().isEmpty())
    }

    @Test fun thePlusBadgeOpensTheCameraOnceYouHaveFlares() {
        val s = session()
        chats(s)
        compose.onNodeWithTag("flare-story-own").performClick()
        postOne()
        compose.waitUntil(10_000) { s.ownPosts().size == 1 }
        compose.onNodeWithTag("flare-story-add").performClick()
        compose.onNodeWithText("Fake shutter").assertIsDisplayed()
    }

    @Test fun aPostThatNoRouteTookIsNotKept() {
        friendsAnswer = "The flare could not be sent to friends"
        val s = session()
        chats(s)
        compose.onNodeWithTag("flare-story-own").performClick()
        postOne()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("The flare could not be sent to friends").fetchSemanticsNodes().isNotEmpty() }
        assertTrue(s.ownPosts().isEmpty())
        compose.onNodeWithContentDescription("Your flare, take a photo or clip").assertIsDisplayed()
    }

    @Test fun holdingYourFlareAsksForTheFlarePage() {
        chats(session())
        compose.onNodeWithTag("flare-story-own").performTouchInput { longClick() }
        assertEquals(1, pages)
        val action = compose.onNodeWithTag("flare-story-own").fetchSemanticsNode().config[SemanticsActions.CustomActions].single()
        assertEquals("Open Flare settings", action.label)
        compose.runOnUiThread { action.action() }
        assertEquals(2, pages)
    }

    @Test fun settingsHasAFlareRowOnlyWhereFlareIsShown() {
        var shown by mutableStateOf(false)
        var opened = 0
        compose.setContent { YapTheme { SettingsScreen(open = {}, back = {}, openFlare = if (shown) ({ opened++ }) else null) } }
        compose.onNodeWithText("On or off, and Hide me now").assertDoesNotExist()
        compose.runOnUiThread { shown = true }
        compose.onNodeWithText("Flare").performScrollTo().performClick()
        assertEquals(1, opened)
    }

    // ---- The Flare page.

    private fun page(s: FlareSession, mesh: Boolean = true) = compose.setContent { YapTheme { FlareScreen(s, mesh, back = {}) } }

    @Test fun thePageShowsTheNoticeOnceWithTheApprovedWords() {
        context.getSharedPreferences("flare-settings", android.content.Context.MODE_PRIVATE).edit().clear().commit()
        page(session(on = false))
        compose.onNodeWithText(FlareNoticeText).assertIsDisplayed()
        compose.onNodeWithTag("flare-notice-ok").performClick()
        compose.onNodeWithTag("flare-notice").assertDoesNotExist()
        assertTrue(FlarePrefs.noticeSeen(context))
    }

    @Test fun theSwitchTurnsFlareOnAndOffAndSavesTheChoice() {
        val s = session(on = false)
        page(s)
        compose.onNodeWithTag("flare-switch").performClick()
        compose.waitForIdle()
        assertTrue(s.on)
        compose.onNodeWithTag("flare-switch").performClick()
        compose.waitForIdle()
        assertFalse(s.on)
        assertFalse("the off choice is saved for the next start", FlarePrefs.wanted(context))
    }

    @Test fun theSwitchNeedsNearbyMessaging() {
        val s = session(on = false)
        page(s, mesh = false)
        compose.onNodeWithTag("flare-switch").assertIsNotEnabled()
        assertFalse(s.on)
        compose.onNodeWithText("Needs nearby messaging", substring = true).assertIsDisplayed()
    }

    @Test fun enhancedSecurityKeepsFlareOffOnThePage() {
        secure = true
        val s = session()
        page(s)
        compose.onNodeWithTag("flare-switch").assertIsNotEnabled()
        compose.onNodeWithTag("flare-hide-me").assertDoesNotExist()
        assertFalse(s.on)
    }

    // ---- The post screen.

    @Test fun aCaptionCanBeTypedButNotPastEightyCharactersAndOnlyOnPhotos() {
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(2)) }
        var sent: Triple<FlareModes, String, Float>? = null
        compose.setContent { YapTheme { FlarePostSheet(FlareDraft.fromCamera(FlareKind.Photo, file, 0), { m, c, p -> sent = Triple(m, c, p) }, {}) } }
        compose.onNodeWithTag("flare-caption").performTextInput("x".repeat(100))
        compose.onNodeWithTag("flare-caption-up").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        // The finished file is made first, unless the capture is already too old to post.
        compose.waitUntil(10_000) { sent != null }
        assertEquals(FlareCaptions.MAX_CHARS, sent!!.second.length)
        assertTrue(sent!!.third < 0.85f)
    }

    @Test fun postingOffersEveryoneNearbyYourFriendsOrBoth() {
        var chosen: FlareModes? = null
        val file = FlareFiles.newFile(context, "webp").also { it.writeBytes(FlareFakeFeed.art(1)) }
        compose.setContent { YapTheme { FlarePostSheet(FlareDraft.fromCamera(FlareKind.Photo, file, 0), { modes, _, _ -> chosen = modes }, {}) } }
        compose.onNodeWithText("Everyone nearby").assertIsDisplayed()
        compose.onNodeWithText("Your friends").assertIsDisplayed()
        compose.onNodeWithTag("flare-mode-nearby").performClick()
        compose.onNodeWithTag("flare-post").performClick()
        compose.waitUntil(10_000) { chosen != null }
        assertEquals(FlareModes(nearby = true, friends = true), chosen)
        compose.onNodeWithTag("flare-mode-friends").performClick()
        compose.onNodeWithTag("flare-mode-nearby").performClick()
        compose.onNodeWithTag("flare-post").assertIsNotEnabled()
    }
}
