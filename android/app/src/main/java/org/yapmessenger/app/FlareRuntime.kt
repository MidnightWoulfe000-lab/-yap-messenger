package org.yapmessenger.app

import android.app.Activity
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** Small Flare switches kept on this phone only. */
internal object FlarePrefs {
    private fun prefs(context: Context) = context.getSharedPreferences("flare-settings", Context.MODE_PRIVATE)
    fun noticeSeen(context: Context) = prefs(context).getBoolean("notice_seen", false)
    fun setNoticeSeen(context: Context) = prefs(context).edit().putBoolean("notice_seen", true).apply()

    /** The camera screen has asked for the microphone once; after that a clip is recorded with or without sound, unasked. */
    fun microphoneAsked(context: Context) = prefs(context).getBoolean("microphone_asked", false)
    fun setMicrophoneAsked(context: Context) = prefs(context).edit().putBoolean("microphone_asked", true).apply()

    /** How many flares have been taken here, counted only until the camera's hint is no longer shown. */
    fun flaresTaken(context: Context) = prefs(context).getInt("flares_taken", 0)
    fun setFlaresTaken(context: Context, count: Int) = prefs(context).edit().putInt("flares_taken", count).apply()

    /** The person's Flare choice. On by default, and kept across restarts until they change it (owner decision, 20 December 2026). */
    fun wanted(context: Context) = prefs(context).getBoolean("wanted", true)
    fun setWanted(context: Context, on: Boolean) = prefs(context).edit().putBoolean("wanted", on).apply()

    /** The stored Enhanced security state (see [FlareEnhancedSecurity]). */
    fun enhanced(context: Context) = prefs(context).getBoolean("enhanced", false)
    fun setEnhanced(context: Context, on: Boolean) = prefs(context).edit().putBoolean("enhanced", on).apply()

    /** "Hide me now" was pressed and the endpoint has not yet deleted the friends flares. */
    fun wipePending(context: Context) = prefs(context).getBoolean("wipe_pending", false)
    fun setWipePending(context: Context, pending: Boolean) = prefs(context).edit().putBoolean("wipe_pending", pending).apply()

    /** When the last friends flare on this phone, own or received, will have expired (0: none). */
    fun friendsHeldUntil(context: Context) = prefs(context).getLong("friends_held_until", 0)
    fun setFriendsHeldUntil(context: Context, until: Long) = prefs(context).edit().putLong("friends_held_until", until).apply()
}

/**
 * Flare is shown, and nearby mode can be active, in debug builds only: the engine's cryptography has had no review.
 */
internal object FlareAvailability {
    val tabShown get() = BuildConfig.DEBUG
}

/** A tapped friend-flare notification asks the app to open the Flare tab, once. */
internal object FlareOpenRequest {
    const val EXTRA = "org.yapmessenger.app.FLARE"
    var requested by mutableStateOf(false)
}

/** Friends' flares are the only ones that notify. Shown like message notifications: lock screen hidden, text only if the person allowed it. */
internal object FlareAlerts {
    private const val CHANNEL = "flare_friends"
    private const val ID = 5

    /** Whether an alert is due: only for a friend's flare, while no Yap screen is open, with message notifications on. */
    fun due(source: FlareSource, foreground: Boolean, enabled: Boolean) = source == FlareSource.Friend && !foreground && enabled

    fun body(post: FlarePost, showText: Boolean) =
        if (!showText) "New flare" else if (post.kind == FlareKind.Clip) "Posted a clip" else "Posted a photo"

    fun show(context: Context, post: FlarePost) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Friends' flares", NotificationManager.IMPORTANCE_DEFAULT).apply {
            description = "A friend posted a flare. Flares from people nearby never make an alert"
            lockscreenVisibility = Notification.VISIBILITY_SECRET
        })
        val open = PendingIntent.getActivity(context, ID, Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(FlareOpenRequest.EXTRA, true),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val notification = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle(post.posterName.ifBlank { "Yap" })
            .setContentText(body(post, NotificationSettings.showText(context)))
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setContentIntent(open).setAutoCancel(true).build()
        runCatching { manager.notify(ID, notification) }
    }

    fun clear(context: Context) { context.getSystemService(NotificationManager::class.java)?.cancel(ID) }
}

/** The one Flare session for the running app and its 1-second housekeeping. */
internal object FlareRuntime {
    private var session: FlareSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var job: Job? = null
    @Volatile private var started = 0
    @Volatile var nearbyOn = true

    fun session(context: Context): FlareSession {
        session?.let { return it }
        val app = context.applicationContext as Application
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) { started++ }
            override fun onActivityStopped(activity: Activity) { started-- }
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
        FlareEnhancedSecurity.load(app)
        return FlareSession(
            wantedInitially = FlarePrefs.wanted(app), saveChoice = { FlarePrefs.setWanted(app, it) },
            friendsHeldInitially = FlarePrefs.friendsHeldUntil(app), saveFriendsHeld = { FlarePrefs.setFriendsHeldUntil(app, it) }
        ).also { s ->
            s.clipVideo = FlareEncoders.choose()
            SecureModel.get(app).flareSession = s
            s.onFriendFlare = { post -> if (FlareAlerts.due(post.source, started > 0, NotificationSettings.messages(app))) FlareAlerts.show(app, post) }
            session = s
        }
    }

    /** Held while a switch changes, so the background loop cannot report a value read just before the change. */
    private val switching = Any()

    private fun tellPolicy(app: Application, s: FlareSession) = synchronized(switching) {
        SecureModel.get(app).flareFriendsPolicy(s.wantsOn(), s.enhancedSecurityOn())
    }

    /** "Turn Flare off" in Enhanced security. The person's own Flare choice is left as it is. */
    fun setEnhanced(context: Context, on: Boolean, s: FlareSession = session(context)) = synchronized(switching) {
        FlareEnhancedSecurity.set(context.applicationContext, on)
        if (on) s.clearForEnhancedSecurity()
        s.tick(nearbyOn)
        sync(context, s)
    }

    /** "Hide me now" on the Flare tab (flare spec 1.9). */
    fun hideMeNow(context: Context, s: FlareSession = session(context)) = synchronized(switching) {
        s.hideMeNow()
        SecureModel.get(context.applicationContext as Application).flareHideMeNow()
        sync(context, s)
    }

    /** Starts or stops the background loop to match whether Flare is on. Safe to call often. */
    fun sync(context: Context, s: FlareSession = session(context)) {
        val app = context.applicationContext
        // Friends flares follow the person's choice and Enhanced security, not nearby messaging.
        tellPolicy(app as Application, s)
        if (s.on && job?.isActive != true) {
            job = scope.launch {
                while (isActive && s.on) {
                    s.tick(nearbyOn)
                    tellPolicy(app as Application, s)
                    SecureModel.get(app as Application).flareShowNearby()
                    delay(1000)
                }
            }
        } else if (!s.on) { job?.cancel(); job = null; FlareAlerts.clear(app); FlareFiles.clear(app) }
    }
}
