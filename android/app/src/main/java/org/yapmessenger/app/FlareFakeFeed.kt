package org.yapmessenger.app

import android.app.Activity
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color as AColor
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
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
import java.util.UUID

/** Small switches kept on this phone only: the first-use notice, and the debug-only test feed. */
internal object FlarePrefs {
    private fun prefs(context: Context) = context.getSharedPreferences("flare-settings", Context.MODE_PRIVATE)
    fun noticeSeen(context: Context) = prefs(context).getBoolean("notice_seen", false)
    fun setNoticeSeen(context: Context) = prefs(context).edit().putBoolean("notice_seen", true).apply()

    /** The person's Flare choice. On by default, and kept across restarts until they change it (owner decision, 20 December 2026). */
    fun wanted(context: Context) = prefs(context).getBoolean("wanted", true)
    fun setWanted(context: Context, on: Boolean) = prefs(context).edit().putBoolean("wanted", on).apply()

    /** The test feed exists only in debug builds. In a release build this is always false, whatever is stored. */
    fun testFeed(context: Context) = BuildConfig.DEBUG && prefs(context).getBoolean("test_feed", false)
    fun setTestFeed(context: Context, on: Boolean) = prefs(context).edit().putBoolean("test_feed", on).apply()
}

/**
 * The Flare tab is built before the mesh part of Flare exists, so in this stage it is shown only in debug builds: a release build has
 * no way to post or receive a flare, and the tab would be a button to nowhere. The mesh stage replaces this with the real switch.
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

/** The one Flare session for the running app, the 1-second housekeeping, and the debug-only test feed. */
internal object FlareRuntime {
    private var session: FlareSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private var job: Job? = null
    @Volatile private var started = 0
    @Volatile var nearbyOn = true

    fun session(context: Context): FlareSession {
        session?.let { return it }
        val app = context.applicationContext as Application
        // Anything left from an earlier run is deleted at start.
        FlareFiles.clear(app)
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) { started++ }
            override fun onActivityStopped(activity: Activity) { started-- }
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
        return FlareSession(wantedInitially = FlarePrefs.wanted(app), saveChoice = { FlarePrefs.setWanted(app, it) }).also { s ->
            s.clipVideo = FlareEncoders.choose()
            SecureModel.get(app).flareSession = s
            s.onFriendFlare = { post -> if (FlareAlerts.due(post.source, started > 0, NotificationSettings.messages(app))) FlareAlerts.show(app, post) }
            session = s
        }
    }

    /** Starts or stops the background loop to match whether Flare is on. Safe to call often. */
    fun sync(context: Context, s: FlareSession = session(context)) {
        val app = context.applicationContext
        // Friends flares follow the person's choice and Enhanced security, not nearby messaging.
        SecureModel.get(app as Application).flareFriendsPolicy(s.wantsOn(), s.enhancedSecurityOn())
        if (s.on && job?.isActive != true) {
            job = scope.launch {
                var next = 0L
                while (isActive && s.on) {
                    s.tick(nearbyOn)
                    SecureModel.get(app as Application).flareFriendsPolicy(s.wantsOn(), s.enhancedSecurityOn())
                    if (FlarePrefs.testFeed(app) && System.currentTimeMillis() >= next) {
                        FlareFakeFeed.deliver(app, s, if (next == 0L) 3 else 1)
                        next = System.currentTimeMillis() + FlareFakeFeed.EVERY_MS
                    }
                    delay(1000)
                }
            }
        } else if (!s.on) { job?.cancel(); job = null; FlareAlerts.clear(app); FlareFiles.clear(app) }
    }
}

/**
 * Made-up flares so the tab, viewer and notifications can be built and tested before the mesh exists. This is a test source only:
 * it runs in debug builds, behind a switch on the Flare screen, and its names say so. A release build never reaches it (see
 * [FlarePrefs.testFeed]), and nothing here is ever described as a real person or a real nearby phone.
 */
internal object FlareFakeFeed {
    const val EVERY_MS = 45_000L
    private val colours = listOf(0xFF314CFF.toInt() to 0xFFC7FF3C.toInt(), 0xFFFF7958.toInt() to 0xFF0D1018.toInt(), 0xFF191E2B.toInt() to 0xFF78A4FF.toInt(), 0xFFA06CF5.toInt() to 0xFFC7FF3C.toInt())
    private val names = listOf("Test Heron", "Test Otter", "Test Lynx", "Test Finch", "Test Pike")
    private var counter = 0

    /** Adds [count] made-up flares: every third one is from a friend, always under the clearly fake name "Test friend". */
    fun deliver(context: Context, session: FlareSession, count: Int) {
        repeat(count) {
            val n = counter++
            val friend = n % 3 == 2
            val file = FlareFiles.newFile(context, "webp")
            file.writeBytes(art(n))
            val post = FlarePost(
                id = UUID.randomUUID().toString(),
                kind = if (n % 4 == 3) FlareKind.Clip else FlareKind.Photo,
                source = if (friend) FlareSource.Friend else FlareSource.Nearby,
                posterName = if (friend) "Test friend" else names[n % names.size],
                posterId = if (friend) "test-friend" else "test-" + names[n % names.size].lowercase().replace(' ', '-'),
                arrivedAt = System.currentTimeMillis(),
                file = file
            )
            session.receive(post)
        }
    }

    /** A plain gradient picture, as a WebP like a real flare. */
    fun art(seed: Int): ByteArray {
        val (a, b) = colours[seed % colours.size]
        val bitmap = Bitmap.createBitmap(540, 720, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawPaint(Paint().apply { shader = LinearGradient(0f, 0f, 540f, 720f, a, b, Shader.TileMode.CLAMP) })
        canvas.drawCircle(270f, 360f, 90f + (seed % 4) * 25f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = AColor.argb(110, 255, 255, 255) })
        return FlareImage.encode(bitmap)
    }
}
