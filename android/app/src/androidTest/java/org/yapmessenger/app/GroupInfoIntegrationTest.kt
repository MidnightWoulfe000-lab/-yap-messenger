package org.yapmessenger.app

import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

/**
 * A group's name, description and picture through the native endpoint on the emulator: a phone makes a
 * group with a name, the second founder sees it, the SuperAdmin renames it and the other phone sees the
 * change line, and a member who is not an admin of the normal group is refused.
 */
class GroupInfoIntegrationTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val messaging get() = File(context.noBackupFilesDir, "messaging")
    private fun repo(name: String) = EndpointRepository(messaging, KeystoreDatabaseKeys(context), name)
    private fun args(vararg pairs: Pair<String, Any>) = JSONObject().apply { pairs.forEach { put(it.first, it.second) } }
    private fun view(repo: EndpointRepository) = repo.call("view").getJSONObject("view")
    private fun groups(repo: EndpointRepository) = view(repo).getJSONObject("groups")
    private fun info(repo: EndpointRepository) = groups(repo).getJSONArray("list").getJSONObject(0).getJSONObject("info")

    private fun frames(repo: EndpointRepository, op: String, values: JSONObject) = repo.call(op, values).getJSONObject("data").getJSONArray("frames")
    private fun add(queue: ArrayDeque<JSONObject>, list: JSONArray) { for (i in 0 until list.length()) queue.add(list.getJSONObject(i)) }

    private fun pump(a: EndpointRepository, b: EndpointRepository) {
        val toA = ArrayDeque<JSONObject>(); val toB = ArrayDeque<JSONObject>()
        add(toB, frames(a, "pair_tick", args("links" to JSONArray(listOf(1)))))
        add(toA, frames(b, "pair_tick", args("links" to JSONArray(listOf(1)))))
        var guard = 0
        while ((toA.isNotEmpty() || toB.isNotEmpty()) && guard++ < 200) {
            toB.removeFirstOrNull()?.let { f -> add(toA, frames(b, "link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))) }
            toA.removeFirstOrNull()?.let { f -> add(toB, frames(a, "link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))) }
        }
        assertTrue(guard < 200)
    }

    private fun carry(from: EndpointRepository, to: EndpointRepository) {
        val packets = from.call("pending", args("force" to true)).getJSONObject("data").getJSONArray("packets")
        for (i in 0 until packets.length()) {
            val packet = packets.getJSONObject(i)
            if (packet.getString("kind") != "envelope") continue
            runCatching { to.call("receive", args("bytes" to packet.getString("bytes"))) }
        }
    }

    private fun settle(a: EndpointRepository, b: EndpointRepository) {
        repeat(4) { a.call("group_tick"); b.call("group_tick"); carry(a, b); carry(b, a) }
    }

    @Test fun aNamedGroupIsRenamedByTheSuperAdminAndTheOtherPhoneSeesIt() {
        val names = listOf("gi-a-${UUID.randomUUID()}", "gi-b-${UUID.randomUUID()}")
        val a = repo(names[0]); val b = repo(names[1])
        try {
            a.open(); b.open()
            // A name is required.
            assertThrows(IllegalStateException::class.java) { a.call("group_create", args("minutes" to 1)) }
            val group = a.call("group_create", args("minutes" to 1, "name" to "Walkers", "description" to "Saturday walks"))
                .getJSONObject("data").getString("group")
            a.call("offer"); b.call("offer")
            a.call("group_invite", args("group" to group))
            val qrA = view(a).getJSONObject("offer").getString("qr"); val qrB = view(b).getJSONObject("offer").getString("qr")
            a.call("scan", args("qr" to qrB, "name" to "Joiner"))
            b.call("scan", args("qr" to qrA, "name" to "Inviter", "join_group" to true))
            pump(a, b)
            val attempt = groups(b).getJSONArray("joins").getJSONObject(0).getString("attempt")
            val sent = b.call("group_join_send", args("attempt" to attempt)).getJSONObject("data").getJSONArray("frames")
            for (i in 0 until sent.length()) sent.getJSONObject(i).let { f ->
                a.call("link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))
            }
            settle(a, b)
            // Both phones show the name and description the creator chose.
            for (p in listOf(a, b)) {
                assertEquals("Walkers", info(p).getString("name"))
                assertEquals("Saturday walks", info(p).getString("description"))
                assertEquals(0, info(p).getJSONArray("changes").length())
            }
            assertTrue(groups(a).getJSONArray("list").getJSONObject(0).getBoolean("can_edit_info"))
            assertFalse(groups(b).getJSONArray("list").getJSONObject(0).getBoolean("can_edit_info"))
            // B is not an admin of a normal group: refused, nothing changes anywhere.
            val refused = b.call("group_info_set", args("group" to group, "name" to "Mine now")).getJSONObject("data")
            assertFalse(refused.getBoolean("valid"))
            settle(a, b)
            assertEquals("Walkers", info(a).getString("name")); assertEquals("Walkers", info(b).getString("name"))
            // The SuperAdmin renames it; the other phone sees the name and one line for the change.
            a.call("group_info_set", args("group" to group, "name" to "Walkers Club", "description" to "Saturday walks"))
            settle(a, b)
            assertEquals("Walkers Club", info(b).getString("name"))
            val lines = info(b).getJSONArray("changes")
            assertEquals(1, lines.length())
            assertEquals("Walkers Club", lines.getJSONObject(0).getString("name"))
            assertFalse(lines.getJSONObject(0).getBoolean("mine"))
            assertTrue(info(a).getJSONArray("changes").getJSONObject(0).getBoolean("mine"))
        } finally { a.close(); b.close(); names.forEach { n -> listOf("", "-wal", "-shm").forEach { File(messaging, "$n.db$it").delete() } } }
    }
}
