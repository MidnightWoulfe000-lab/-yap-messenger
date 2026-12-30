package org.yapmessenger.app

import org.json.JSONObject
import java.io.File
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit

/** The engine as the host calls it; only the flare thread does. */
internal interface FlareEngineCalls {
    fun input(json: String, blob: ByteArray?, monoMs: Long, wallMs: Long): Boolean
    fun poll(): ByteArray?
    fun media(flare: String): ByteArray?
    fun release(flare: String, monoMs: Long, wallMs: Long)
    fun close()
}

internal class NativeFlareEngine(storeCapBytes: Long, bootCount: Int) : FlareEngineCalls {
    private val handle = NativeBridge.flareOpen(storeCapBytes, bootCount).also { check(it > 0) { "Flare engine did not open" } }
    override fun input(json: String, blob: ByteArray?, monoMs: Long, wallMs: Long) = NativeBridge.flareInput(handle, json, blob, monoMs, wallMs)
    override fun poll() = NativeBridge.flarePoll(handle)
    override fun media(flare: String) = NativeBridge.flareMedia(handle, flare)
    override fun release(flare: String, monoMs: Long, wallMs: Long) = NativeBridge.flareRelease(handle, flare, monoMs, wallMs)
    override fun close() = NativeBridge.flareClose(handle)
}

/**
 * Nearby Flare's host (flare engine specification 5.2). One flare thread makes every engine call. Mesh threads only leave
 * state in the [FlareLane]; media is inspected on its own bounded worker; the engine's actions are carried out here.
 * Debug builds only: the engine's cryptography has had no review.
 */
internal class FlareHost(
    private val engine: FlareEngineCalls,
    /** Where this phone's copies of received flares live, in the cache. */
    private val folder: () -> File,
    /** The stored hidden-poster list, private and left out of backup. */
    private val hiddenFile: File,
    private val mono: () -> Long,
    private val wall: () -> Long,
    private val log: (String) -> Unit = {},
    /** "Hide me now" turns Flare off; this stores that. */
    private val storeOff: () -> Unit = {},
    private val inspect: (ByteArray, (() -> Unit) -> Unit) -> JSONObject = FlareProbe::facts,
    private val decode: (File, Boolean, Int) -> android.graphics.Bitmap? = ::flareBitmap,
    inspectDeadlineMs: Long = INSPECT_DEADLINE_MS,
    thumbnailDeadlineMs: Long = THUMBNAIL_DEADLINE_MS
) : FlareLinks, FlareMediaGuard {
    private val lane = FlareLane()
    private val tasks = ArrayDeque<() -> Unit>()
    private val signal = Object()
    private val peers = ConcurrentHashMap<Long, MeshHub.Peer>()
    private val timers = Executors.newSingleThreadScheduledExecutor { Thread(it, "yap-flare-timer").apply { isDaemon = true } }
    private val inspector = FlareWorker("yap-flare-inspector", 4, inspectDeadlineMs) { paused ->
        task { step(JSONObject().put("type", "inspector_paused").put("paused", paused)) }
    }
    private val thumbnails = FlareWorker("yap-flare-thumbnail", 8, thumbnailDeadlineMs)
    private val poster = Executors.newSingleThreadExecutor { Thread(it, "yap-flare-post").apply { isDaemon = true } }
    @Volatile private var active = false
    @Volatile private var closed = false
    @Volatile var session = 0L; private set
    /** Flares the engine has delivered and not deleted. */
    private val posts = LinkedHashMap<String, FlarePost>()
    private val offered = HashSet<String>()
    @Volatile private var shownIn: FlareSession? = null
    private val waitingPosts = HashMap<Long, (String?) -> Unit>()
    private var nextPost = 1L
    /** Posts whose screen has had no answer yet; closing answers them. */
    private val unanswered: MutableSet<(String?) -> Unit> = ConcurrentHashMap.newKeySet()
    private val thread = Thread({ loop() }, "yap-flare").apply { isDaemon = true; start() }

    init { timers.scheduleWithFixedDelay({ lane.tick(); wake() }, 1, 1, TimeUnit.SECONDS) }

    // ---- Switches (1.9). The stored values go in once at start, before the first link or message is handled.

    fun start(switches: FlareSwitches) {
        val hidden = runCatching { if (hiddenFile.isFile) JSONObject(hiddenFile.readText()) else null }.getOrNull()
        lane.start(switches, hidden)
        active = switches.nearbyActive
        wake()
    }

    fun change(edit: (FlareSwitches) -> FlareSwitches) {
        if (lane.change(edit)) { active = lane.current()?.nearbyActive == true; wake() }
    }

    fun hideMeNow() {
        // Before the stored switches are in there is nothing in memory to clear, only the stored hidden posters.
        if (!lane.hideMeNow()) { hiddenFile.delete(); storeOff(); return }
        active = false
        storeOff()
        wake()
    }

    // ---- From the mesh threads. State only: nothing here blocks or calls the engine.

    override val nearbyActive get() = active && !closed
    override fun linkUp(peer: MeshHub.Peer) {
        peers[peer.number] = peer
        lane.linkUp(peer.number, when (peer.link) { MeshLink.BLUETOOTH -> "bluetooth"; MeshLink.WIFI_AWARE -> "aware"; MeshLink.WIFI_DIRECT -> "direct"; else -> "wifi" })
        wake()
    }
    override fun linkDown(peer: MeshHub.Peer) { peers.remove(peer.number); lane.linkDown(peer.number); wake() }
    override fun frame(peer: MeshHub.Peer, type: Int, payload: ByteArray) = lane.frame(peer.number, type, payload).also { wake() }
    override fun overload(peer: MeshHub.Peer) { lane.overload(peer.number); wake() }
    override fun written(peer: MeshHub.Peer, frame: Long, millis: Long, ok: Boolean) { lane.written(peer.number, frame, millis, ok); wake() }
    override fun dropped(peer: MeshHub.Peer, frame: Long) { lane.dropped(peer.number, frame); wake() }

    // ---- From the screens.

    /**
     * Posts a picture or clip the camera took to the phones linked now. [done] gets null when the engine accepted it, or why
     * not. Accepted is all that is claimed: nothing says another phone has it.
     */
    fun post(kind: FlareKind, media: ByteArray, capturedAtElapsed: Long, done: (String?) -> Unit) {
        // Exactly one answer, whatever happens to the request.
        lateinit var answer: (String?) -> Unit
        answer = { error -> if (unanswered.remove(answer)) done(error) }
        unanswered += answer
        if (closed) return answer(NOT_AVAILABLE)
        try {
            poster.execute {
                val prepared = try { prepare(kind, media, capturedAtElapsed) }
                    catch (e: Throwable) { log("flare: ${e.javaClass.simpleName}"); Triple(null, CANNOT_SEND, null) }
                val request = prepared.first
                if (request == null) answer(prepared.second) else task {
                    val id = nextPost++
                    waitingPosts[id] = answer
                    // A refused input has no action that would answer it.
                    val taken = try { step(request.put("post_ref", id), prepared.third) }
                        catch (e: Exception) { log("flare: ${e.javaClass.simpleName}"); false }
                    if (!taken) waitingPosts.remove(id)?.invoke(CANNOT_SEND)
                }
            }
        } catch (_: RejectedExecutionException) { answer(NOT_AVAILABLE) }
    }

    /** The request, or why not, and the bytes to send. */
    private fun prepare(kind: FlareKind, media: ByteArray, capturedAtElapsed: Long): Triple<JSONObject?, String?, ByteArray?> {
        val clip = kind == FlareKind.Clip
        val what = if (clip) "clip" else "photo"
        val bytes = if (clip) media else FlareProbe.plainPhoto(media) ?: return Triple(null, "That photo can't be sent to people nearby.", null)
        if (bytes.size > if (clip) FlareFriendsLimits.CLIP_MAX else FlareFriendsLimits.PHOTO_MAX) return Triple(null, "That $what is too big to send to people nearby.", null)
        return try {
            val facts = inspect(bytes) {}
            val captured = (wall() - (mono() - capturedAtElapsed).coerceAtLeast(0)) / 1000
            Triple(JSONObject().put("type", "post").put("clip", clip).put("jpeg", !clip && FlareProbe.isJpeg(bytes))
                .put("width", facts.getLong("width")).put("height", facts.getLong("height"))
                .put("duration_ms", if (clip) facts.getLong("duration_ms").coerceAtMost(15_000) else 0)
                .put("captured_at_s", captured), null, bytes)
        } catch (_: Exception) { Triple(null, "That $what can't be sent to people nearby.", null) }
    }

    /** Shows delivered flares in [target], now and whenever [show] is called. */
    fun attach(target: FlareSession) {
        synchronized(posts) { if (shownIn !== target) { shownIn = target; offered.clear() } }
        show()
    }

    /** Hands the screen's session anything it has not had. A session that is off takes nothing and is asked again later. */
    fun show() {
        val target = shownIn ?: return
        synchronized(posts) {
            if (!target.on) return
            posts.values.filter { it.id !in offered }.forEach { offered += it.id; target.receive(it) }
        }
    }

    override fun picture(post: FlarePost, maxEdge: Int, done: (android.graphics.Bitmap?) -> Unit) {
        val at = session
        val file = post.file ?: return done(null)
        thumbnails.submit({ decode(file, post.kind == FlareKind.Clip, maxEdge) }) { outcome ->
            val current = at == session && synchronized(posts) { post.id in posts }
            when {
                !current -> done(null)
                outcome is FlareWorker.Outcome.Done && outcome.value != null -> done(outcome.value)
                outcome is FlareWorker.Outcome.Paused -> done(null)
                else -> { reject(post); done(null) }
            }
        }
    }

    /** The screen could not decode it: the engine deletes it and will not take it again. */
    override fun reject(post: FlarePost) {
        post.unplayable = true
        task { step(JSONObject().put("type", "reject").put("session", session).put("flare", post.id)) }
    }
    override fun hideFlare(post: FlarePost) { task { step(JSONObject().put("type", "hide").put("flare", post.id)) } }
    override fun hidePoster(posterId: String) { task { step(JSONObject().put("type", "hide").put("poster", posterId)) } }

    fun heldPosts(): List<FlarePost> = synchronized(posts) { posts.values.toList() }

    // ---- The flare thread.

    private fun wake() = synchronized(signal) { signal.notifyAll() }
    private fun task(run: () -> Unit) = synchronized(signal) { tasks.addLast(run); signal.notifyAll() }

    private fun loop() {
        while (!closed) {
            synchronized(signal) { while (!closed && tasks.isEmpty() && !lane.hasWork()) signal.wait() }
            if (closed) break
            try {
                // Control first, then one of the screens' or workers' requests, then one frame.
                lane.takeControl().forEach { step(it.json, it.blob) }
                synchronized(signal) { tasks.removeFirstOrNull() }?.invoke()
                lane.takeFrame()?.let { step(it.json, it.blob) }
            } catch (e: Exception) { log("flare: ${e.javaClass.simpleName}") }
        }
        runCatching { engine.close() }
    }

    /** False when the engine refused the input. */
    private fun step(json: JSONObject, blob: ByteArray? = null): Boolean {
        val taken = engine.input(json.toString(), blob, mono(), wall())
        if (!taken) log("flare: the engine refused ${json.optString("type")}")
        val out = engine.poll() ?: return taken
        val records = ByteBuffer.wrap(out)
        fun part() = ByteArray(records.int).also { records.get(it) }
        while (records.hasRemaining()) {
            val action = JSONObject(String(part(), Charsets.UTF_8))
            act(action, part())
        }
        return taken
    }

    private fun act(a: JSONObject, blob: ByteArray) {
        when (a.getString("type")) {
            "send" -> {
                val link = a.getLong("link"); val frame = a.getLong("frame")
                val peer = peers[link]
                if (peer == null) lane.dropped(link, frame)
                else peer.sendFlare(frame, a.optString("offer").ifEmpty { null }, a.optInt("entry"), blob)
            }
            "cancel_entry" -> peers[a.getLong("link")]?.cancelFlare(a.getString("offer"), a.getInt("entry"))
            "cancel" -> peers[a.getLong("link")]?.cancelFlare()
            "close" -> peers[a.getLong("link")]?.close("Flare: ${a.getString("reason").lowercase()}")
            "inspect" -> {
                val answer = JSONObject().put("type", "inspected").put("session", a.getLong("session")).put("op", a.getLong("op")).put("flare", a.getString("flare"))
                inspector.submit({ onAbort -> inspect(blob, onAbort) }) { outcome ->
                    task {
                        step(when (outcome) {
                            is FlareWorker.Outcome.Done -> answer.put("result", "facts").put("facts", outcome.value)
                            FlareWorker.Outcome.Paused -> answer.put("result", "paused")
                            FlareWorker.Outcome.Failed -> answer.put("result", "failed")
                        })
                    }
                }
            }
            "deliver" -> if (!a.getBoolean("own")) deliver(a)
            "delete" -> delete(a.getString("flare"))
            "session" -> session = a.getLong("session")
            "hidden_save" -> save(a.getJSONObject("list"))
            "posted" -> waitingPosts.remove(a.getLong("post_ref"))?.invoke(null)
            "post_refused" -> waitingPosts.remove(a.getLong("post_ref"))?.invoke(refusal(a.getString("reason")))
            // "notice": the screen that hid something or switched Enhanced security on says so itself.
        }
        // A written-frame pause ends on a timer of its own, not the next tick.
        if (a.getString("type") == "send") try { timers.schedule({ lane.tick(); wake() }, PACING_WAKE_MS, TimeUnit.MILLISECONDS) } catch (_: RejectedExecutionException) { }
    }

    /** The engine's own flares are not shown in the feed, as the friends route's are not. */
    private fun deliver(a: JSONObject) {
        val id = a.getString("flare")
        val media = engine.media(id) ?: return
        val clip = a.getBoolean("clip")
        val extension = if (clip) "mp4" else if (FlareProbe.isJpeg(media)) "jpg" else "webp"
        // A random name: never the flare's ID or the poster's key.
        val file = try { File(folder().apply { mkdirs() }, "n-${UUID.randomUUID()}.$extension").also { it.writeBytes(media) } }
            catch (e: java.io.IOException) { log("flare: could not keep a copy"); return }
        val post = FlarePost(id, if (clip) FlareKind.Clip else FlareKind.Photo, FlareSource.Nearby, a.getString("name"), a.getString("poster"), wall(), file)
        post.guard = this
        synchronized(posts) { posts[id] = post; offered.remove(id) }
        show()
    }

    /** "Delete" always drops every copy the host holds and is answered with a release. */
    private fun delete(id: String) {
        val post = synchronized(posts) { offered.remove(id); posts.remove(id) }
        if (post != null) {
            post.file?.delete()
            // One that could not be played keeps its tile, which says so, until it would have gone anyway.
            if (!post.unplayable) shownIn?.dropNearby(setOf(id))
        }
        engine.release(id, mono(), wall())
    }

    private fun save(list: JSONObject) {
        try {
            if (list.getJSONArray("entries").length() == 0) { hiddenFile.delete(); return }
            val part = File(hiddenFile.path + ".new")
            part.writeText(list.toString())
            if (!part.renameTo(hiddenFile)) { hiddenFile.delete(); check(part.renameTo(hiddenFile)) }
        } catch (e: Exception) { log("flare: hidden list not saved") }
    }

    private fun refusal(reason: String) = when (reason) {
        "NotActive" -> "Flare for people nearby is off."
        "InspectorPaused", "NoSlot", "TableFull" -> "Yap is busy with other flares. Try again shortly."
        "RateLimit" -> "You can post 2 flares a minute to people nearby."
        "CaptureTooOld" -> "That was taken more than 2 minutes ago, so people nearby can't have it."
        "ClockRange" -> "Check this phone's clock."
        else -> "That can't be sent to people nearby."
    }

    fun close() {
        if (closed) return
        closed = true
        active = false
        timers.shutdownNow(); poster.shutdown(); inspector.close(); thumbnails.close()
        wake()
        runCatching { thread.join(2_000) }
        unanswered.toList().forEach { it(NOT_AVAILABLE) }
    }

    companion object {
        const val INSPECT_DEADLINE_MS = 3_000L
        const val THUMBNAIL_DEADLINE_MS = 5_000L
        const val NOT_AVAILABLE = "Flare for people nearby is not available."
        const val CANNOT_SEND = "That can't be sent to people nearby."
        private const val PACING_WAKE_MS = 250L

        /**
         * The engine's cap on held media: the lower of 195 MiB and a quarter of the heap (1.8), halved because each flare held
         * also has a copy in the cache, less the two copies a stuck inspector may hold.
         */
        fun storeCap(heapBytes: Long) = (minOf(204_800_000L, heapBytes / 4) / 2 - 2 * 256_000L).coerceAtLeast(1_048_576L)

        fun create(context: android.content.Context): FlareHost? = try {
            val app = context.applicationContext
            // Nothing from an earlier run survives a restart.
            FlareFiles.clear(app)
            val heap = app.getSystemService(android.app.ActivityManager::class.java).memoryClass * 1_048_576L
            val boot = android.provider.Settings.Global.getInt(app.contentResolver, android.provider.Settings.Global.BOOT_COUNT, 0)
            FlareHost(NativeFlareEngine(storeCap(heap), boot), { FlareFiles.folder(app) }, File(app.noBackupFilesDir, "flare-hidden.json"),
                android.os.SystemClock::elapsedRealtime, System::currentTimeMillis, MeshLog::i, { FlarePrefs.setWanted(app, false) })
        } catch (e: Exception) { MeshLog.i("flare: unavailable, ${e.javaClass.simpleName}"); null }
        catch (e: LinkageError) { MeshLog.i("flare: native part missing"); null }
    }
}
