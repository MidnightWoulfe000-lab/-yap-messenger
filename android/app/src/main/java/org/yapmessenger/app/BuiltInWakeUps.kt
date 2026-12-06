package org.yapmessenger.app

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.IBinder
import org.json.JSONObject
import java.io.BufferedReader
import java.io.File
import java.io.IOException
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.URL
import java.security.SecureRandom

/**
 * Built-in wake-ups (docs/proposals/internet-v2-stage2.md, section 2): no extra app. Yap keeps one
 * quiet connection to a public ntfy server, listening on its own private topic. A friend paired in
 * person is given the topic's address and posts an empty message to it (through Tor) after sending;
 * that makes this phone collect at once. Nothing here is encrypted or secret beyond the topic name:
 * the server learns that the phone was woken and when, and (when connected directly) this phone's
 * internet address. The topic and its address are never logged.
 */
internal object BuiltInWakeUps : WakeUps {
    override val id = "built_in"
    override val label = "Built-in (no extra app)"
    override fun available(context: Context) = true
    /** The model decides when to listen (it owns the settings), so starting and stopping go through it. */
    override fun start(context: Context) { SecureModel.get(context.applicationContext as Application).syncWakeUps() }
    override fun stop(context: Context) { WakeListener.stop(context.applicationContext) }
}

/** What the listener needs to know: which topic, and whether to listen through Tor. */
internal data class BuiltInConfig(val topic: String, val viaTor: Boolean, val server: String = WakeTopic.DEFAULT_SERVER, val torDir: File? = null)

/** Topic names, addresses, stream events and retry timing. All pure, so all tested. */
internal object WakeTopic {
    /** The public ntfy server (configurable here; the address friends are given is built from it). */
    const val DEFAULT_SERVER = "https://ntfy.envs.net"
    const val MIN_LENGTH = 32
    private const val LENGTH = 40
    private const val ALPHABET = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"

    /** A fresh random topic: 40 URL-safe characters (about 238 bits), from the system's secure random. */
    fun generate(random: SecureRandom = SecureRandom()): String =
        buildString(LENGTH) { repeat(LENGTH) { append(ALPHABET[random.nextInt(ALPHABET.length)]) } }

    fun isValid(topic: String) = topic.length in MIN_LENGTH..64 && topic.all { it in ALPHABET }

    /** The address a friend posts to, handed to the endpoint like a UnifiedPush address. */
    fun pushUrl(server: String, topic: String) = "${server.trimEnd('/')}/$topic"

    /** The long-lived JSON stream for the topic, replaying nothing older than `since` (a unix time in seconds, or a message id). */
    fun streamUrl(server: String, topic: String, since: String) = "${pushUrl(server, topic)}/json?since=$since"

    /** First wait 5 seconds, doubling each time, never more than 5 minutes. `failures` counts from 1. */
    fun backoffMs(failures: Int): Long = (5_000L shl (failures - 1).coerceIn(0, 6)).coerceAtMost(300_000L)

    /** How long one listening call may last before Yap asks again (ntfy sends a keepalive about every 45 seconds). */
    const val LISTEN_MS = 300_000L
}

internal sealed interface NtfyEvent {
    data object Open : NtfyEvent
    data object Keepalive : NtfyEvent
    /** Something was posted to the topic. Its content is never read. */
    data class Message(val id: String) : NtfyEvent
    data object Other : NtfyEvent
}

/** One line of ntfy's JSON stream. Anything unreadable is [NtfyEvent.Other]. */
internal fun parseNtfyLine(line: String): NtfyEvent {
    val text = line.trim()
    val a = text.indexOf('{'); val b = text.lastIndexOf('}')
    if (a < 0 || b < a) return NtfyEvent.Other
    val json = try { JSONObject(text.substring(a, b + 1)) } catch (_: Exception) { return NtfyEvent.Other }
    return when (json.optString("event")) {
        "open" -> NtfyEvent.Open
        "keepalive" -> NtfyEvent.Keepalive
        "message" -> NtfyEvent.Message(json.optString("id").take(64))
        else -> NtfyEvent.Other
    }
}

/** Listens once: returns the id of the first message, or null when the time is up with nothing. Throws on any failure. */
internal fun interface WakeSource {
    fun listen(config: BuiltInConfig, since: String, waitMs: Long): String?
}

/** Straight to the server: lower battery, and the server sees this phone's internet address. */
internal class DirectWakeSource : WakeSource {
    @Volatile private var open: HttpURLConnection? = null

    fun cancel() { runCatching { open?.disconnect() } }

    override fun listen(config: BuiltInConfig, since: String, waitMs: Long): String? {
        val deadline = System.nanoTime() + waitMs * 1_000_000
        // Failures are rethrown as the class name only: some messages contain the address.
        try {
            val connection = URL(WakeTopic.streamUrl(config.server, config.topic, since)).openConnection() as HttpURLConnection
            open = connection
            connection.connectTimeout = 20_000
            connection.readTimeout = 100_000
            connection.setRequestProperty("Accept", "application/x-ndjson")
            connection.setRequestProperty("User-Agent", "yap")
            if (connection.responseCode != 200) throw IOException("status ${connection.responseCode}")
            BufferedReader(InputStreamReader(connection.inputStream, Charsets.UTF_8)).use { reader ->
                while (System.nanoTime() < deadline) {
                    val line = reader.readLine() ?: throw IOException("closed")
                    val event = parseNtfyLine(line)
                    if (event is NtfyEvent.Message) return event.id
                }
            }
            return null
        } catch (error: Exception) {
            throw IOException(error.javaClass.simpleName)
        } finally {
            runCatching { open?.disconnect() }; open = null
        }
    }
}

/** Through Tor (Arti, in native code): hides this phone's internet address from the server, and uses more battery. */
internal class TorWakeSource(private val native: (String, JSONObject) -> JSONObject = ::nativeInternetCall) : WakeSource {
    override fun listen(config: BuiltInConfig, since: String, waitMs: Long): String? {
        val dir = config.torDir ?: throw IOException("no Tor directory")
        val answer = try {
            native("internet_listen", JSONObject().put("path", dir.absolutePath).put("url", WakeTopic.pushUrl(config.server, config.topic))
                .put("since", since).put("wait_ms", waitMs))
        } catch (error: Exception) { throw IOException(error.javaClass.simpleName) }
        return if (answer.optBoolean("message")) answer.optString("id") else null
    }
}

/**
 * The listening loop, without any Android in it. [step] does one listen and returns how long to
 * pause before the next: nothing after a message, a moment after a quiet round, and growing delays
 * (5 seconds to 5 minutes) after errors. [nudge] (the network came back) forgets the failures.
 */
internal class WakeLoop(
    private val config: () -> BuiltInConfig?,
    private val source: (BuiltInConfig) -> WakeSource,
    private val onMessage: () -> Unit,
    private val seconds: () -> Long = { System.currentTimeMillis() / 1000 },
    private val log: (String) -> Unit = { MeshLog.i("wake-ups: $it") },
) {
    private var failures = 0
    private var since: String? = null
    private var lastId = ""
    private var topic: String? = null
    @Volatile var nudged = false; private set

    fun nudge() { failures = 0; nudged = true }
    fun acknowledgeNudge() { nudged = false }

    /** Returns the pause in milliseconds, or -1 when there is nothing to listen to any more. */
    fun step(): Long {
        val cfg = config() ?: return -1
        if (topic != cfg.topic || since == null) { topic = cfg.topic; since = seconds().toString() }
        return try {
            val id = source(cfg).listen(cfg, since!!, WakeTopic.LISTEN_MS)
            failures = 0
            if (id != null) {
                since = id.ifEmpty { seconds().toString() }
                // The same message shown to us twice (a replay after `since`) is one wake-up, not two.
                if (id.isNotEmpty() && id == lastId) { log("same wake-up message again; ignored"); return 0 }
                lastId = id
                log("woken")
                onMessage()
                0
            } else 1_000
        } catch (error: Exception) {
            failures += 1
            val wait = WakeTopic.backoffMs(failures)
            log("connection lost (${error.message.orEmpty().take(40)}); trying again in ${wait / 1000} s")
            wait
        }
    }
}

/** Owns the listening thread, the network callback and the small foreground service. One per process. */
internal object WakeListener {
    private val lock = Object()
    private var thread: Thread? = null
    private var loop: WakeLoop? = null
    private var direct: DirectWakeSource? = null
    private var running: BuiltInConfig? = null
    private var callback: ConnectivityManager.NetworkCallback? = null
    @Volatile private var generation = 0

    /** Makes listening match `config` (null: stop). `meshRunning` means the nearby service already keeps the process alive. */
    fun sync(app: Application, config: BuiltInConfig?, onMessage: () -> Unit, meshRunning: Boolean) {
        if (config == null) { stop(app); return }
        synchronized(lock) {
            if (running != config || thread?.isAlive != true) {
                stopLocked(app)
                running = config
                val mine = ++generation
                val directSource = DirectWakeSource()
                direct = directSource
                val torSource = TorWakeSource()
                val loop = WakeLoop(
                    config = { if (generation == mine) running else null },
                    source = { if (it.viaTor) torSource else directSource },
                    onMessage = { WakeHold.hold(app); onMessage() })
                this.loop = loop
                thread = Thread({
                    while (generation == mine) {
                        val pause = loop.step()
                        if (pause < 0) break
                        if (pause > 0) synchronized(lock) {
                            if (!loop.nudged && generation == mine) runCatching { lock.wait(pause) }
                            loop.acknowledgeNudge()
                        }
                    }
                }, "yap-wake-listener").apply { isDaemon = true; start() }
                watchNetwork(app, loop)
            }
        }
        // A foreground service keeps the process alive. With nearby messaging on, that service already does.
        if (meshRunning) runCatching { app.stopService(Intent(app, WakeService::class.java)) }
        else WakeService.start(app)
    }

    fun stop(context: Context) {
        synchronized(lock) { stopLocked(context.applicationContext) }
        runCatching { context.applicationContext.stopService(Intent(context.applicationContext, WakeService::class.java)) }
    }

    private fun stopLocked(context: Context) {
        generation++
        running = null
        direct?.cancel(); direct = null
        loop = null
        thread = null
        callback?.let { runCatching { context.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) } }
        callback = null
        lock.notifyAll()
    }

    /** When a network comes back, forget the waiting and try at once. */
    private fun watchNetwork(app: Application, loop: WakeLoop) {
        val manager = app.getSystemService(ConnectivityManager::class.java) ?: return
        val registered = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) { synchronized(lock) { loop.nudge(); lock.notifyAll() } }
        }
        runCatching { manager.registerDefaultNetworkCallback(registered); callback = registered }
    }
}

/**
 * The small foreground service that lets Yap keep its one connection open while no screen is
 * showing. Android type `specialUse` (see the manifest): no daily time limit, unlike `dataSync`
 * on Android 15. It only holds the process; [WakeListener] does the listening.
 */
class WakeService : Service() {
    companion object {
        private const val CHANNEL = "wakeups"
        private const val ID = 3

        /** Call while a Yap screen is visible or from a boot receiver: Android 12+ refuses other background starts. */
        fun start(context: Context) {
            runCatching { context.startForegroundService(Intent(context, WakeService::class.java)) }
        }
    }

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Ready for new messages", NotificationManager.IMPORTANCE_LOW).apply {
            description = "Shown while Yap keeps one quiet connection open so friends can wake it"
            lockscreenVisibility = Notification.VISIBILITY_SECRET
            setShowBadge(false)
        })
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle("Yap is ready for new messages")
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setOngoing(true)
            .setContentIntent(open)
            .build()
        try {
            // The specialUse type exists from Android 14; older versions take no type.
            if (Build.VERSION.SDK_INT >= 34) startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            else startForeground(ID, notification)
        } catch (_: Exception) {
            // Android refused (for example a background start). Stay off rather than crash.
            stopSelf()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_NOT_STICKY
    override fun onBind(intent: Intent?): IBinder? = null
}

/**
 * Keeps the processor awake for a short while after a wake-up, so collecting through Tor can
 * finish with the screen off. Without it Android may suspend the phone mid-collect.
 */
internal object WakeHold {
    const val HOLD_MS = 120_000L
    private var lock: android.os.PowerManager.WakeLock? = null

    @Synchronized fun hold(context: Context) {
        val held = lock ?: (context.getSystemService(android.os.PowerManager::class.java) ?: return)
            .newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "yap:wake-up").apply { setReferenceCounted(false) }
            .also { lock = it }
        runCatching { held.acquire(HOLD_MS) }
    }
}
