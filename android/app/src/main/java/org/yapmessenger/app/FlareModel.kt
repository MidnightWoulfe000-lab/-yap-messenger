package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File

/*
 * Flare: the rules and the in-memory state behind Flare. Nothing here sends or receives anything. Flares from people nearby
 * come from FlareHost (the engine and the mesh), friends' flares from the endpoint. Nothing is written to the message store: a
 * flare's media lives in a cache folder that is emptied when the app starts.
 *
 * The numbers come from docs/proposals/flare-v1.md and flare-engine-spec-v1.md.
 */

internal enum class FlareKind { Photo, Clip }

/** Where a flare came from: strangers nearby (throwaway name) or a friend (real name, over the internet route). */
internal enum class FlareSource { Nearby, Friend }

/** The modes a flare is posted in. Both at once is allowed. */
internal data class FlareModes(val nearby: Boolean, val friends: Boolean) {
    val any get() = nearby || friends
}

/** One flare that has arrived on this phone. [file] is Yap's own copy, in the Flare cache folder. */
internal class FlarePost(
    val id: String,
    val kind: FlareKind,
    val source: FlareSource,
    /** A throwaway name for [FlareSource.Nearby], the friend's real name for [FlareSource.Friend]. */
    val posterName: String,
    /** The throwaway key's id for nearby flares, the friend's contact id for friends' flares. */
    val posterId: String,
    val arrivedAt: Long,
    val file: File?,
    /** Set when this phone hid the flare or its poster. */
    var doNotPassOn: Boolean = false,
    /** This phone's own post, kept to be watched again. It is never sent from this copy and never passed on. */
    val own: Boolean = false
) {
    /** When Yap deletes its copy. */
    var expiresAt: Long = arrivedAt + FlareRules.life(source)
    /** Set for a flare from someone nearby. */
    var guard: FlareMediaGuard? = null
    /** The platform could not decode it. */
    var unplayable by mutableStateOf(false)
}

/**
 * Taken when a post is made, and needed to keep a copy of it once a route has accepted it. A ticket from before Flare was stopped
 * or switched off keeps nothing: what was deleted then does not come back.
 */
internal data class OwnTicket(val era: Int, val postedAt: Long)

/** Why a post was not made. */
internal enum class PostResult { Posted, FlareOff, NothingChosen, TooOld, TooFast, ClipNotSupported, CaptionTooLong }

/** Why Flare could not be switched on. */
internal enum class SwitchResult { On, NeedsNearbyMessaging, EnhancedSecurity }

/** The one named check for Enhanced security (see [FlareEnhancedSecurity]). */
internal fun interface EnhancedSecurityCheck { fun isOn(): Boolean }

internal object FlareRules {
    /** A flare must be shot at most this long before it is posted (owner decision). */
    const val MAX_CAPTURE_AGE_MS = 2 * 60_000L
    /** Nearby flares are deleted from Yap's copy this long after they arrived. */
    const val NEARBY_LIFE_MS = 20 * 60_000L
    /** Friends' flares last like a story. */
    const val FRIEND_LIFE_MS = 24 * 60 * 60_000L
    /** A hidden throwaway name stays hidden as long as the name lasts (it changes after 6 hours). */
    const val NAME_LIFE_MS = 6 * 60 * 60_000L
    const val POSTS_PER_WINDOW = 2
    const val WINDOW_MS = 60_000L
    const val CLIP_MAX_SECONDS = 15

    /** True when a photo or clip taken at [capturedAt] may still be posted at [now] (both from the same clock). */
    fun captureFresh(capturedAt: Long, now: Long) = now >= capturedAt && now - capturedAt <= MAX_CAPTURE_AGE_MS

    fun life(source: FlareSource) = if (source == FlareSource.Nearby) NEARBY_LIFE_MS else FRIEND_LIFE_MS
}

/** A photo or clip just taken by Yap's own camera, with the moment it was taken. There is no way to make one from a gallery picture. */
internal class FlareDraft private constructor(
    val kind: FlareKind,
    val file: File,
    /** Taken from the phone's monotonic clock, so changing the date cannot make an old picture look new. */
    val capturedAtElapsed: Long
) {
    companion object {
        /** Only the in-app camera calls this, straight after capture. */
        fun fromCamera(kind: FlareKind, file: File, capturedAtElapsed: Long) = FlareDraft(kind, file, capturedAtElapsed)
    }
}

/** At most [FlareRules.POSTS_PER_WINDOW] posts in any [FlareRules.WINDOW_MS] (2 a minute). */
internal class PostLimiter {
    private val times = ArrayDeque<Long>()
    /** Records a post at [now] and returns true, or returns false (recording nothing) when the limit is reached. */
    fun tryPost(now: Long): Boolean {
        while (times.isNotEmpty() && now - times.first() >= FlareRules.WINDOW_MS) times.removeFirst()
        if (times.size >= FlareRules.POSTS_PER_WINDOW) return false
        times.addLast(now)
        return true
    }
    fun clear() = times.clear()
}

/** Whether a phone can encode clips: only with a hardware H.264 or HEVC encoder (otherwise photos only). */
internal enum class ClipVideo(val mime: String) { Hevc("video/hevc"), Avc("video/avc") }

internal data class EncoderCandidate(val mime: String, val hardware: Boolean)

/** HEVC where a hardware encoder exists, else H.264; null (photos only) when there is neither. Software encoders never count. */
internal fun chooseClipEncoder(encoders: List<EncoderCandidate>): ClipVideo? = when {
    encoders.any { it.hardware && it.mime.equals(ClipVideo.Hevc.mime, true) } -> ClipVideo.Hevc
    encoders.any { it.hardware && it.mime.equals(ClipVideo.Avc.mime, true) } -> ClipVideo.Avc
    else -> null
}

/**
 * Everything Flare shows and decides. The clock is injected (milliseconds) so the rules can be tested.
 * [now] is one clock for arrival, expiry and switch-off; capture age uses [FlareDraft.capturedAtElapsed] against [elapsed].
 */
internal class FlareSession(
    private val now: () -> Long = System::currentTimeMillis,
    private val elapsed: () -> Long = android.os.SystemClock::elapsedRealtime,
    private val enhancedSecurity: EnhancedSecurityCheck = FlareEnhancedSecurity.check,
    private val delete: (File) -> Unit = { runCatching { it.delete() } },
    /** The person's saved choice (owner decision: Flare is on by default and the choice survives restarts). */
    wantedInitially: Boolean = true,
    /** Called whenever the person's choice changes, so it can be saved. */
    private val saveChoice: (Boolean) -> Unit = {},
    /** When the last friends flare on this phone will have expired, saved so that a restart still knows there is one. */
    friendsHeldInitially: Long = 0,
    private val saveFriendsHeld: (Long) -> Unit = {}
) {
    private val all = ArrayList<FlarePost>()
    /** Your own posts, watched from "Your flare". In memory only, like the rest. */
    private val mine = ArrayList<FlarePost>()
    /** The ids of flares that have been on screen. In memory only, and forgotten when the flare goes. */
    private val seen = HashSet<String>()
    private var era = 0
    private val hiddenPosters = HashMap<String, Long>()
    private val limiter = PostLimiter()
    private var revision by mutableIntStateOf(0)
    private var onSince: Long? = null
    private var wanted = wantedInitially
    private var friendsHeldUntil = friendsHeldInitially
    /** When this phone's own nearby post will have expired. The engine holds it; it is not in the feed. */
    private var ownNearbyUntil = 0L

    /** Called for a friend's flare that arrived while Flare is on. The Android layer shows the notification. */
    var onFriendFlare: ((FlarePost) -> Unit)? = null

    /** Whether posting is possible at all (a hardware encoder is not needed for photos). */
    var clipVideo: ClipVideo? = null

    val on: Boolean get() { revision; return onSince != null }

    /** Whether Enhanced security is on right now (Flare is off and cannot be turned on while it is). */
    fun enhancedSecurityOn() = enhancedSecurity.isOn()

    /** The person's choice (saved). Flare runs only while this is true, nearby messaging is on and Enhanced security is off. */
    @Synchronized fun wantsOn(): Boolean { revision; return wanted }

    /** The person turned the Flare switch on. Turning it on is refused while Enhanced security is on or nearby messaging is off. */
    @Synchronized fun switchOn(nearbyMessagingOn: Boolean): SwitchResult {
        if (enhancedSecurity.isOn()) return SwitchResult.EnhancedSecurity
        if (!nearbyMessagingOn) return SwitchResult.NeedsNearbyMessaging
        choose(true)
        start()
        return SwitchResult.On
    }

    /**
     * The person turned the Flare switch off: the choice is saved as off and Flare stops. Flares already received are hidden, not
     * deleted, and show again if Flare is switched back on before they expire (owner decision, 20 December 2026). Hidden names stay hidden.
     */
    @Synchronized fun switchOff() { choose(false); onSince = null; ownNearbyUntil = 0; limiter.clear(); deleteOwn(); bump() }

    /** "Hide me now" (flare spec 1.9): every flare and hidden name goes, and the choice is saved as off until the person turns Flare on. */
    @Synchronized fun hideMeNow() { choose(false); stop(); holdFriendsUntil(0) }

    /** Enhanced security went on: as "Hide me now", but the person's choice is left as it is. */
    @Synchronized fun clearForEnhancedSecurity() { stop(); holdFriendsUntil(0) }

    /**
     * Whether turning Flare off for Enhanced security would delete anything. Friends flares hidden by an earlier switch-off are
     * still stored by the endpoint, so they are counted until they would have expired.
     */
    @Synchronized fun holdsFlares(): Boolean { val t = now(); return all.isNotEmpty() || mine.isNotEmpty() || t < friendsHeldUntil || t < ownNearbyUntil }

    private fun holdFriendsUntil(until: Long) { if (until != friendsHeldUntil) { friendsHeldUntil = until; saveFriendsHeld(until) } }

    private fun choose(want: Boolean) { if (wanted != want) { wanted = want; saveChoice(want) }; bump() }
    private fun start() { if (onSince == null) { onSince = now(); bump() } }

    private fun deleteOwn() {
        era++
        mine.forEach { it.file?.let(delete) }
        mine.clear()
    }

    /** Deletes [gone] from the feed, its copies from the cache, and forgets that they were seen. */
    private fun remove(gone: List<FlarePost>) {
        gone.forEach { it.file?.let(delete); seen.remove(it.id) }
        all.removeAll(gone.toSet())
        bump()
    }

    /** Ends Flare and clears every copy and hidden name. The saved choice is not touched. */
    private fun stop() {
        onSince = null
        ownNearbyUntil = 0
        deleteOwn()
        hiddenPosters.clear(); limiter.clear()
        remove(all.toList())
    }

    /**
     * Housekeeping, called about once a second and whenever the state changes. Enhanced security overrides the saved choice without
     * changing it: Flare stops and clears while it is on, and returns to the saved choice (on by default) when it goes off again.
     * Only the person's own switch changes the saved choice. Flare starts by itself when the saved choice is on and nearby messaging is on;
     * when nearby messaging goes off it stops but the choice stays, so it resumes with nearby messaging. Flares that have lived their
     * time are deleted (also while hidden by the switch being off), and old hidden names forgotten.
     */
    @Synchronized fun tick(nearbyMessagingOn: Boolean) {
        if (enhancedSecurity.isOn()) { if (onSince != null || all.isNotEmpty() || mine.isNotEmpty() || hiddenPosters.isNotEmpty()) stop(); holdFriendsUntil(0); return }
        val t = now()
        val gone = all.filter { t >= it.expiresAt }
        if (gone.isNotEmpty()) remove(gone)
        val spent = mine.filter { t >= it.expiresAt }
        if (spent.isNotEmpty()) { spent.forEach { it.file?.let(delete) }; mine.removeAll(spent.toSet()); bump() }
        if (hiddenPosters.values.removeAll { t - it >= FlareRules.NAME_LIFE_MS }) bump()
        if (onSince == null) { if (wanted && nearbyMessagingOn) start(); return }
        if (!nearbyMessagingOn) stop()
    }

    /** A flare arrived. Ignored when Flare is off or this id is already held. Flares from a hidden poster are kept hidden and never passed on. */
    @Synchronized fun receive(post: FlarePost): Boolean {
        if (onSince == null || all.any { it.id == post.id }) { post.file?.let(delete); return false }
        if (post.source == FlareSource.Nearby && post.posterId in hiddenPosters) post.doNotPassOn = true
        all += post
        if (post.source == FlareSource.Friend) holdFriendsUntil(maxOf(friendsHeldUntil, post.arrivedAt + FlareRules.FRIEND_LIFE_MS))
        bump()
        if (post.source == FlareSource.Friend) onFriendFlare?.invoke(post)
        return true
    }

    /** The endpoint no longer holds or shows these friends' flares (expired, deleted or hidden): their copies go from the feed and the cache. */
    @Synchronized fun drop(ids: Set<String>) {
        val gone = all.filter { it.source == FlareSource.Friend && it.id in ids }
        if (gone.isNotEmpty()) remove(gone)
    }

    /** Nearby flares the engine has deleted (expired, hidden or cleared): their copies go from the feed and the cache. */
    @Synchronized fun dropNearby(ids: Set<String>) {
        val gone = all.filter { it.source == FlareSource.Nearby && it.id in ids }
        if (gone.isNotEmpty()) remove(gone)
    }

    /** What the feed shows, newest first: expired flares and hidden posters left out. */
    @Synchronized fun visible(): List<FlarePost> {
        revision
        if (onSince == null) return emptyList()
        val t = now()
        return all.filter { t < it.expiresAt && !(it.source == FlareSource.Nearby && it.posterId in hiddenPosters) }
            .sortedByDescending { it.arrivedAt }
    }

    /** Your own flares that can still be watched, oldest first. */
    @Synchronized fun ownPosts(): List<FlarePost> {
        revision
        if (onSince == null) return emptyList()
        val t = now()
        return mine.filter { t < it.expiresAt }
    }

    /** The circles for the top of Chats. */
    @Synchronized fun stories(): FlareStories = flareStories(visible(), ownPosts()) { it in seen }

    @Synchronized fun isSeen(id: String): Boolean { revision; return id in seen }

    /** The flare has been on screen. Only a flare that is held can be marked, so that no id outlives its flare. */
    @Synchronized fun markSeen(id: String) { if (all.any { it.id == id } && seen.add(id)) bump() }

    /** How long this phone will go on holding [post], in milliseconds. */
    fun remaining(post: FlarePost): Long = (post.expiresAt - now()).coerceAtLeast(0)

    /** A ticket for a post just made; see [keepOwn]. */
    @Synchronized fun ownTicket() = OwnTicket(era, now())

    /**
     * A route ([route]: the phones nearby, or friends) has accepted your post [id]. Keeps a copy to watch until it would expire on
     * that route, or until the later of the two when both accept it. [copy] writes the file, the first time only. Keeps nothing,
     * and returns false, when Flare has been switched off or stopped since [ticket] was taken. This says nothing about whether
     * anyone has received it.
     */
    @Synchronized fun keepOwn(ticket: OwnTicket, id: String, kind: FlareKind, route: FlareSource, copy: () -> File?): Boolean {
        if (onSince == null || enhancedSecurity.isOn() || ticket.era != era) return false
        val until = ticket.postedAt + FlareRules.life(route)
        if (now() >= until) return false
        val held = mine.firstOrNull { it.id == id }
        if (held != null) held.expiresAt = maxOf(held.expiresAt, until)
        else {
            val file = copy() ?: return false
            mine += FlarePost(id, kind, route, "Your flare", "", ticket.postedAt, file, own = true).apply { expiresAt = until }
        }
        bump()
        return true
    }

    /** The flare itself, hidden and marked not to be passed on. */
    @Synchronized fun hideFlare(id: String) { all.firstOrNull { it.id == id }?.let { it.doNotPassOn = true; it.guard?.hideFlare(it) }; bump() }

    /** Hides a throwaway name on this phone until the name changes. Everything from that name is marked not to be passed on. */
    @Synchronized fun hidePoster(posterId: String) {
        hiddenPosters[posterId] = now()
        val theirs = all.filter { it.source == FlareSource.Nearby && it.posterId == posterId }
        theirs.forEach { it.doNotPassOn = true }
        theirs.firstNotNullOfOrNull { it.guard }?.hidePoster(posterId)
        bump()
    }

    @Synchronized fun isHidden(posterId: String) = posterId in hiddenPosters
    @Synchronized fun heldPosts(): List<FlarePost> = all.toList()

    /**
     * Posting from a draft taken by the camera. Refuses an old picture (checked now, at post time), a flare when Flare is off, no mode
     * chosen, a clip on a phone without a hardware encoder, and more than 2 a minute. Sending is the caller's work.
     */
    @Synchronized fun post(draft: FlareDraft, modes: FlareModes, caption: String = ""): PostResult {
        if (onSince == null) return PostResult.FlareOff
        if (enhancedSecurity.isOn()) return PostResult.FlareOff
        if (!modes.any) return PostResult.NothingChosen
        if (FlareCaptions.check(caption) == CaptionCheck.TooLong) return PostResult.CaptionTooLong
        if (!FlareRules.captureFresh(draft.capturedAtElapsed, elapsed())) return PostResult.TooOld
        if (draft.kind == FlareKind.Clip && clipVideo == null) return PostResult.ClipNotSupported
        if (!limiter.tryPost(now())) return PostResult.TooFast
        if (modes.friends) holdFriendsUntil(now() + FlareRules.FRIEND_LIFE_MS)
        if (modes.nearby) ownNearbyUntil = now() + FlareRules.NEARBY_LIFE_MS
        return PostResult.Posted
    }

    private fun bump() { revision++ }
}

/**
 * Flare's one view of Enhanced security: the "Turn Flare off" row on that page, which the page's master switch also sets. It is
 * stored and read at start. Every place that must switch Flare off for it goes through this.
 */
internal object FlareEnhancedSecurity {
    @Volatile var on: Boolean = false
        private set
    val check = EnhancedSecurityCheck { on }
    fun load(context: android.content.Context): Boolean = FlarePrefs.enhanced(context).also { on = it }
    fun set(context: android.content.Context, value: Boolean) { FlarePrefs.setEnhanced(context, value); on = value }
}

/** What a nearby flare's copy is guarded by: its media is from a stranger and is only decoded through here. */
internal interface FlareMediaGuard {
    /** A picture of [post], made on a bounded worker. Null when it cannot be shown. */
    fun picture(post: FlarePost, maxEdge: Int, done: (android.graphics.Bitmap?) -> Unit)
    fun reject(post: FlarePost)
    fun hideFlare(post: FlarePost)
    fun hidePoster(posterId: String)
}
