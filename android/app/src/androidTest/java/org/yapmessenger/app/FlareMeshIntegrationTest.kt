package org.yapmessenger.app

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Nearby Flare end to end on one device: the native engine, the host, the platform's inspection and two or more mesh link
 * layers joined by loopback sockets. It shows the wiring works. It says nothing about radios, heat, battery or speed.
 */
@RunWith(AndroidJUnit4::class)
class FlareMeshIntegrationTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val sockets = mutableListOf<Socket>()
    private val phones = mutableListOf<Phone>()
    private val root by lazy { File(context.cacheDir, "flare-mesh-test").apply { deleteRecursively(); mkdirs() } }

    private inner class Phone(val name: String, switches: FlareSwitches = ON) {
        @Volatile var offset = 0L
        @Volatile var storedOff = false
        val messages = CopyOnWriteArrayList<ByteArray>()
        val hidden = File(root, "$name-hidden.json")
        val folder = File(root, name)
        var host = newHost(switches)
        private val elapsed = { System.nanoTime() / 1_000_000 }
        var hub = newHub()

        private fun newHost(switches: FlareSwitches) = FlareHost(NativeFlareEngine(FlareHost.storeCap(256L shl 20), 1), { folder }, hidden,
            { SystemClock.elapsedRealtime() + offset }, System::currentTimeMillis, storeOff = { storedOff = true }).also { it.start(switches) }
        private fun newHub() = MeshHub(report = {}, changed = {}, record = { _, type, bytes -> if (type == MeshFrames.ENVELOPE) messages += bytes },
            elapsed = elapsed, idleTimeoutMs = 300_000, flare = host).also { it.start() }

        /** As after the process was stopped: a new engine reading the same stored hidden list. */
        fun restart() { hub.close(); host.close(); host = newHost(ON); hub = newHub() }
        fun held() = host.heldPosts()
        fun close() { hub.close(); host.close() }
    }

    private fun phone(name: String, switches: FlareSwitches = ON) = Phone(name, switches).also { phones += it }

    private fun link(a: Phone, b: Phone) {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { server ->
            val client = Socket(InetAddress.getLoopbackAddress(), server.localPort)
            val accepted = server.accept()
            sockets += client; sockets += accepted
            val before = a.hub.connections().size to b.hub.connections().size
            a.hub.attach(MeshStream(client.getInputStream(), client.getOutputStream(), client), MeshTransport.WIFI, outbound = true)
            b.hub.attach(MeshStream(accepted.getInputStream(), accepted.getOutputStream(), accepted), MeshTransport.WIFI, outbound = false)
            waitFor { a.hub.connections().size > before.first && b.hub.connections().size > before.second }
            Thread.sleep(300) // the engines hear of a new link just after the link layer does
        }
    }

    @After fun tearDown() { phones.forEach { it.close() }; sockets.forEach { runCatching { it.close() } }; root.deleteRecursively() }

    private fun waitFor(timeoutMs: Long = 20_000, condition: () -> Boolean) {
        val until = SystemClock.elapsedRealtime() + timeoutMs
        while (!condition()) { check(SystemClock.elapsedRealtime() < until) { "condition not met" }; Thread.sleep(20) }
    }

    private fun picture(width: Int, height: Int, format: Bitmap.CompressFormat, noise: Int = 0): ByteArray {
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        canvas.drawColor(Color.rgb(49, 76, 255))
        val random = java.util.Random(1)
        val paint = Paint()
        repeat(noise) { paint.color = random.nextInt() or (0xFF shl 24); canvas.drawCircle(random.nextInt(width).toFloat(), random.nextInt(height).toFloat(), 3f, paint) }
        return ByteArrayOutputStream().also { bitmap.compress(format, 80, it) }.toByteArray()
    }

    @Suppress("DEPRECATION")
    private val webp get() = if (android.os.Build.VERSION.SDK_INT >= 30) Bitmap.CompressFormat.WEBP_LOSSY else Bitmap.CompressFormat.WEBP

    /** Posts and waits for the engine's answer: null means accepted. */
    private fun post(from: Phone, kind: FlareKind, media: ByteArray): String? {
        val answer = LinkedBlockingQueue<String>()
        from.host.post(kind, media, SystemClock.elapsedRealtime() + from.offset) { answer += it ?: "" }
        return answer.poll(20, TimeUnit.SECONDS)!!.ifEmpty { null }
    }

    private fun quiet() = Thread.sleep(2_500)

    @Test fun aPhotoTravelsOnceToLinkedPhonesOnlyAndHidingItsPosterSticks() {
        val a = phone("a"); val b = phone("b"); val c = phone("c")
        link(a, b)
        quiet()
        assertTrue("two phones with empty feeds exchange nothing", b.held().isEmpty())
        val sent = picture(720, 960, webp, noise = 200)
        assertNull(post(a, FlareKind.Photo, sent))
        waitFor { b.held().size == 1 }
        val got = b.held().single()
        assertEquals(FlareSource.Nearby, got.source)
        assertTrue(got.posterName, got.posterName.matches(Regex("\\S+ \\S+ \\d\\d")))
        assertArrayEquals(FlareProbe.plainPhoto(sent), got.file!!.readBytes())
        assertFalse(got.file.name.contains(got.id) || got.file.name.contains(got.posterId))
        assertTrue("our own is not shown to us", a.held().isEmpty())
        // A link opened after the post is not in its snapshot.
        link(b, c); link(a, c)
        quiet()
        assertTrue(c.held().isEmpty())
        assertEquals(1, b.held().size)

        val shown = LinkedBlockingQueue<Boolean>()
        b.host.picture(got, 360) { shown += it != null }
        assertEquals(true, shown.poll(10, TimeUnit.SECONDS))

        val session = FlareSession(enhancedSecurity = { false }, wantedInitially = true).apply { switchOn(true) }
        b.host.attach(session)
        assertEquals(listOf(got.id), session.visible().map { it.id })
        session.hidePoster(got.posterId)
        waitFor { b.held().isEmpty() }
        assertFalse(got.file.exists())
        assertTrue(session.heldPosts().isEmpty())
        waitFor { b.hidden.isFile }

        // The hide outlives the process, and the same poster's next flare is refused at its head.
        b.restart(); link(a, b)
        assertNull(post(a, FlareKind.Photo, picture(300, 300, webp, noise = 5)))
        quiet()
        assertTrue(b.held().isEmpty())
    }

    @Test fun aLargeJpegAndAFullSizeMessageArriveTogether() {
        val a = phone("a"); val b = phone("b")
        link(a, b)
        var noise = 9_000
        var sent = picture(960, 1_280, Bitmap.CompressFormat.JPEG, noise)
        while (FlareProbe.plainPhoto(sent)!!.size > FlareFriendsLimits.PHOTO_MAX) { noise = noise * 4 / 5; sent = picture(960, 1_280, Bitmap.CompressFormat.JPEG, noise) }
        val message = ByteArray(MeshFrames.MAX_FRAME - 1) { (it % 251).toByte() }
        assertNull(post(a, FlareKind.Photo, sent))
        repeat(5) { a.hub.connections().single().send(MeshFrames.ENVELOPE, message) }
        waitFor { b.held().size == 1 && b.messages.size == 5 }
        assertArrayEquals(FlareProbe.plainPhoto(sent), b.held().single().file!!.readBytes())
        assertTrue(b.messages.all { it.contentEquals(message) })
    }

    @Test fun theSwitchesDoWhatTheyShould() {
        val a = phone("a"); val b = phone("b", ON.copy(nearbyOn = false))
        link(a, b)
        assertNull(post(a, FlareKind.Photo, picture(200, 200, webp, noise = 3)))
        quiet()
        assertTrue("an inactive phone stays linked and takes nothing", b.held().isEmpty())
        assertEquals(1, b.hub.connections().size)
        assertEquals("Flare for people nearby is off.", post(b, FlareKind.Photo, picture(200, 200, webp)))

        // The sender tries again a minute after an offer nobody answered.
        b.host.change { it.copy(nearbyOn = true) }
        a.offset = 11_000; quiet()
        a.offset = 75_000
        waitFor { b.held().size == 1 }

        val copy = b.held().single().file!!
        b.host.change { it.copy(enhanced = true) }
        waitFor { b.held().isEmpty() }
        assertFalse(b.host.nearbyActive)
        assertFalse(copy.exists())
        b.host.change { it.copy(enhanced = false) }
        assertTrue("back to the stored choice", b.host.nearbyActive)
        quiet()
        assertTrue("nothing deleted comes back", b.held().isEmpty())

        b.host.hideMeNow()
        assertTrue(b.storedOff)
        assertFalse(b.host.nearbyActive)
        b.host.change { it.copy(enhanced = true) }
        b.host.change { it.copy(enhanced = false) }
        assertFalse(b.host.nearbyActive)
    }

    @Test fun aClipArrivesAfterThePlatformHasInspectedIt() {
        val a = phone("a"); val b = phone("b")
        link(a, b)
        val clip = clip()
        val facts = FlareProbe.facts(clip) {}
        assertEquals("video/avc", facts.getJSONArray("tracks").getString(0))
        assertFalse(facts.getBoolean("location"))
        assertNull(post(a, FlareKind.Clip, clip))
        waitFor { b.held().size == 1 }
        assertEquals(FlareKind.Clip, b.held().single().kind)
        assertArrayEquals(clip, b.held().single().file!!.readBytes())
    }

    @Test fun mediaThatCannotBeInspectedIsNeverShownOrPosted() {
        val a = phone("a")
        val junk = byteArrayOf(0, 0, 0, 16) + "ftypisom".toByteArray() + ByteArray(2_000)
        assertNotNull(post(a, FlareKind.Clip, junk))
        assertNotNull(post(a, FlareKind.Photo, ByteArray(100)))
    }

    /** A second of small H.264 video, made with the platform's encoder. */
    private fun clip(): ByteArray {
        val file = File(root, "clip.mp4")
        val format = MediaFormat.createVideoFormat("video/avc", 320, 240).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, 100_000); setInteger(MediaFormat.KEY_FRAME_RATE, 10); setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
        }
        val codec = MediaCodec.createEncoderByType("video/avc")
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        val surface = codec.createInputSurface()
        codec.start()
        val muxer = MediaMuxer(file.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        var track = -1
        val info = MediaCodec.BufferInfo()
        fun drain(end: Boolean) {
            while (true) {
                val index = codec.dequeueOutputBuffer(info, 10_000)
                if (index == MediaCodec.INFO_TRY_AGAIN_LATER) { if (!end) return }
                else if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) { track = muxer.addTrack(codec.outputFormat); muxer.start() }
                else if (index >= 0) {
                    if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0 && info.size > 0) muxer.writeSampleData(track, codec.getOutputBuffer(index)!!, info)
                    codec.releaseOutputBuffer(index, false)
                    if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return
                }
            }
        }
        repeat(10) { i ->
            val canvas = surface.lockCanvas(null)
            canvas.drawColor(if (i % 2 == 0) Color.BLUE else Color.GREEN)
            surface.unlockCanvasAndPost(canvas)
            drain(false)
            Thread.sleep(100)
        }
        codec.signalEndOfInputStream()
        drain(true)
        codec.stop(); codec.release(); muxer.stop(); muxer.release(); surface.release()
        return file.readBytes()
    }

    private companion object {
        val ON = FlareSwitches(flareOn = true, enhanced = false, nearbyOn = true, internetOn = true)
    }
}
