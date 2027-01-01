package org.yapmessenger.app

import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

class EndpointIntegrationTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val messaging get() = File(context.noBackupFilesDir, "messaging")
    private fun repo(name: String, keys: DatabaseKeys = KeystoreDatabaseKeys(context), folder: File = messaging) = EndpointRepository(folder, keys, name)
    private fun args(vararg pairs: Pair<String, Any>) = JSONObject().apply { pairs.forEach { put(it.first, it.second) } }
    private fun view(repo: EndpointRepository) = repo.call("view").getJSONObject("view")
    private fun packets(repo: EndpointRepository): List<JSONObject> {
        val packets = repo.call("pending", args("force" to true)).getJSONObject("data").getJSONArray("packets")
        return (0 until packets.length()).map(packets::getJSONObject).filter { it.getString("kind") == "envelope" }
    }
    private fun transfer(a: EndpointRepository, b: EndpointRepository) {
        packets(a).forEach {
            val result = b.call("receive", args("bytes" to it.getString("bytes"))).getJSONObject("data")
            a.call("ack", args("key" to result.getString("custody")))
        }
    }
    /** Hands everything `a` has queued to `b` over one nearby link, with the mesh operations the app uses. */
    private fun transferOverNearbyMesh(a: EndpointRepository, b: EndpointRepository) {
        fun link() = args("link" to 1)
        fun frame(bytes: String) = args("link" to 1, "bytes" to bytes)
        a.mesh("mesh_link_open", link()); b.mesh("mesh_link_open", link())
        val queued = packets(a)
        assertTrue(queued.isNotEmpty())
        queued.forEach {
            val key = it.getString("key")
            a.mesh("mesh_stamp", args("key" to key, "stamp" to encodeToken(EffortStamp.make(decodeToken(key)))))
        }
        a.mesh("mesh_tick", link())
        val offer = a.mesh("mesh_offer", link()).getString("frame")
        val want = b.mesh("mesh_offered", frame(offer)).getString("frame")
        val frames = a.mesh("mesh_want", frame(want)).getJSONArray("frames")
        assertTrue(frames.length() > 0)
        for (i in 0 until frames.length()) {
            val sent = frames.getJSONObject(i)
            val got = b.mesh("mesh_envelope", args("link" to 1, "type" to sent.getInt("type"), "bytes" to sent.getString("bytes"), "mine" to true))
            a.mesh("mesh_ack", frame(got.getString("ack")))
            val result = b.call("receive", args("bytes" to got.getString("deliver"))).getJSONObject("data")
            a.call("ack", args("key" to result.getString("custody")))
        }
    }
    /** Moves QR v2 pairing frames (PAIR_FIND, PAIR_HANDSHAKE, PAIR_DATA) between two endpoints over one link. */
    private fun pairOverOneLink(a: EndpointRepository, b: EndpointRepository) {
        fun frames(repo: EndpointRepository, op: String, values: JSONObject) = repo.call(op, values).getJSONObject("data").getJSONArray("frames")
        val toA = ArrayDeque<JSONObject>(); val toB = ArrayDeque<JSONObject>()
        fun add(queue: ArrayDeque<JSONObject>, list: org.json.JSONArray) { for (i in 0 until list.length()) queue.add(list.getJSONObject(i)) }
        add(toB, frames(a, "pair_tick", args("links" to org.json.JSONArray(listOf(1)))))
        add(toA, frames(b, "pair_tick", args("links" to org.json.JSONArray(listOf(1)))))
        var guard = 0
        while ((toA.isNotEmpty() || toB.isNotEmpty()) && guard++ < 200) {
            toB.removeFirstOrNull()?.let { f -> add(toA, frames(b, "link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))) }
            toA.removeFirstOrNull()?.let { f -> add(toB, frames(a, "link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))) }
        }
        assertTrue(guard < 200)
    }
    @Test fun nativePairingEncryptedCommitRestartAndAuthenticatedDelivery() {
        val names = listOf("test-a-${UUID.randomUUID()}", "test-b-${UUID.randomUUID()}")
        // A folder each, so each phone has its own carrier file.
        val folders = names.map { File(messaging, "$it-phone") }
        fun phone(i: Int) = repo(names[i], folder = folders[i])
        var a = phone(0); var b = phone(1)
        try {
            a = phone(0).also { it.open() }
            b = phone(1).also { it.open() }
            val offerA = view(a).getJSONObject("offer"); val offerB = view(b).getJSONObject("offer")
            a.call("scan", args("qr" to offerB.getString("qr"), "name" to "Bob"))
            b.call("scan", args("qr" to offerA.getString("qr"), "name" to "Alice"))
            pairOverOneLink(a, b)
            assertTrue(view(a).getJSONArray("contacts").getJSONObject(0).getBoolean("ready"))
            val contact = view(a).getJSONArray("contacts").getJSONObject(0).getString("id")
            val text = "Private restart test 🌍 ${UUID.randomUUID()}"
            a.call("send", args("contact" to contact, "text" to text))
            // Nothing readable in the database or its log, and no plain SQLite header.
            listOf("", "-wal").forEach { suffix ->
                val saved = File(folders[0], "${names[0]}.db$suffix").takeIf { it.exists() }?.readBytes() ?: ByteArray(0)
                assertFalse(saved.copyOf(minOf(16, saved.size)).toString(Charsets.ISO_8859_1).startsWith("SQLite format"))
                assertFalse(saved.toString(Charsets.ISO_8859_1).contains(text))
            }
            a.close(); b.close()
            a = phone(0).also { it.open() }
            b = phone(1).also { it.open() }
            transferOverNearbyMesh(a, b); transfer(b, a)
            // Kept until the receipt comes back, so only now is nothing left to carry.
            assertEquals(0, a.mesh("mesh_count").getInt("own"))
            assertEquals("Delivered", view(a).getJSONArray("messages").getJSONObject(0).getString("status"))
            assertEquals(text, view(b).getJSONArray("messages").getJSONObject(0).getString("body"))
            assertEquals(0, view(a).getInt("queued"))
        } finally { a.close(); b.close(); names.forEach(::clean); folders.forEach { it.deleteRecursively() } }
    }
    @Test fun damagedDatabaseMissingKeyAndWrongKeyFailClosed() {
        val name = "test-corrupt-${UUID.randomUUID()}"
        try {
            repo(name).also { it.open(); it.close() }
            val file = File(messaging, "$name.db")
            // Closing folds the log into the file, so the header page really holds the damage.
            val original = file.readBytes()
            val bad = original.clone(); bad[100] = (bad[100].toInt() xor 1).toByte(); file.writeBytes(bad)
            File(messaging, "$name.db-wal").delete(); File(messaging, "$name.db-shm").delete()
            val corrupted = repo(name)
            assertTrue(runCatching { corrupted.open() }.isFailure); assertTrue(corrupted.locked)
            file.writeBytes(original)
            // A lost key never resets or replaces the database.
            File(messaging, "$name.key").delete()
            val lost = repo(name)
            assertTrue(runCatching { lost.open() }.isFailure); assertTrue(lost.locked)
            assertArrayEquals(original, file.readBytes())
        } finally { clean(name) }
    }
    @Test fun wrongKeyLocksAndPublishesNoResult() {
        val name = "test-wrongkey-${UUID.randomUUID()}"
        try {
            repo(name).also { it.open(); it.close() }
            val other = object : DatabaseKeys { override fun key(name: String, create: Boolean) = "00".repeat(32) }
            val repo = repo(name, other)
            assertTrue(runCatching { repo.open() }.isFailure); assertTrue(repo.locked)
            assertTrue(runCatching { repo.call("pending") }.isFailure)
            val good = repo(name); good.open(); assertFalse(good.locked); good.close()
        } finally { clean(name) }
    }
    private fun clean(name: String) {
        listOf(".db", ".db-wal", ".db-shm", ".key", ".key.bak").forEach { File(messaging, "$name$it").delete() }
    }
}
