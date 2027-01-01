package org.yapmessenger.app

import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

/**
 * Real groups through the native endpoint on the emulator: one phone makes a group, a second scans in as
 * the second founder, the first sends the log and its key as pieces, and text crosses. Every call is
 * one the host makes (`group_create`, `group_invite`, `group_join_send`, `group_tick`, `receive`).
 */
class GroupIntegrationTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val messaging get() = File(context.noBackupFilesDir, "messaging")
    private fun repo(name: String) = EndpointRepository(messaging, KeystoreDatabaseKeys(context), name)
    private fun args(vararg pairs: Pair<String, Any>) = JSONObject().apply { pairs.forEach { put(it.first, it.second) } }
    private fun view(repo: EndpointRepository) = repo.call("view").getJSONObject("view")
    private fun groups(repo: EndpointRepository) = view(repo).getJSONObject("groups")

    private fun frames(repo: EndpointRepository, op: String, values: JSONObject) = repo.call(op, values).getJSONObject("data").getJSONArray("frames")
    private fun add(queue: ArrayDeque<JSONObject>, list: JSONArray) { for (i in 0 until list.length()) queue.add(list.getJSONObject(i)) }

    /** Moves the pairing frames between two phones over one link until nothing is left to send. */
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

    /** Every envelope `from` holds goes to `to`; refusals (repeats, not for it) are fine. */
    private fun carry(from: EndpointRepository, to: EndpointRepository) {
        val packets = from.call("pending", args("force" to true)).getJSONObject("data").getJSONArray("packets")
        for (i in 0 until packets.length()) {
            val packet = packets.getJSONObject(i)
            if (packet.getString("kind") != "envelope") continue
            runCatching { to.call("receive", args("bytes" to packet.getString("bytes"))) }
        }
    }

    private fun settle(a: EndpointRepository, b: EndpointRepository) {
        repeat(4) {
            a.call("group_tick"); b.call("group_tick")
            carry(a, b); carry(b, a)
        }
    }

    @Test fun twoPhonesMakeAGroupAndSendText() {
        val names = listOf("grp-a-${UUID.randomUUID()}", "grp-b-${UUID.randomUUID()}")
        val a = repo(names[0]); val b = repo(names[1])
        try {
            a.open(); b.open()
            val group = a.call("group_create", args("minutes" to 1, "name" to "Test group")).getJSONObject("data").getString("group")
            // The group is in nobody's list until the second founder joins.
            assertEquals(0, groups(a).getJSONArray("list").length())
            a.call("offer"); b.call("offer")
            a.call("group_invite", args("group" to group))
            val qrA = view(a).getJSONObject("offer").getString("qr"); val qrB = view(b).getJSONObject("offer").getString("qr")
            a.call("scan", args("qr" to qrB, "name" to "Joiner"))
            b.call("scan", args("qr" to qrA, "name" to "Inviter", "join_group" to true))
            pump(a, b)
            assertEquals("invitation_received", groups(b).getJSONArray("joins").getJSONObject(0).getString("state"))
            val attempt = groups(b).getJSONArray("joins").getJSONObject(0).getString("attempt")
            val sent = b.call("group_join_send", args("attempt" to attempt)).getJSONObject("data").getJSONArray("frames")
            for (i in 0 until sent.length()) sent.getJSONObject(i).let { f ->
                a.call("link_frame", args("link" to 1, "kind" to f.getInt("kind"), "bytes" to f.getString("bytes")))
            }
            // The sponsor's job made the Genesis: the group is in A's chat list with one event.
            val list = groups(a).getJSONArray("list")
            assertEquals(1, list.length())
            assertEquals(group, list.getJSONObject(0).getString("id"))
            assertEquals("Waiting to be let in", 1, groups(b).getJSONArray("waiting").length())

            // A sends the log and its key; B answers with its own. Then text crosses both ways.
            settle(a, b)
            assertEquals(2, groups(b).getJSONArray("list").getJSONObject(0).getInt("members"))
            assertEquals(0, groups(b).getJSONArray("waiting").length())
            a.call("group_send", args("group" to group, "text" to "hello from A"))
            b.call("group_send", args("group" to group, "text" to "hello from B"))
            settle(a, b)
            fun texts(repo: EndpointRepository): List<String> {
                val chat = groups(repo).getJSONObject("chats").optJSONArray(group) ?: return emptyList()
                return (0 until chat.length()).map { chat.getJSONObject(it).getString("text") }
            }
            assertTrue(texts(b).contains("hello from A"))
            assertTrue(texts(a).contains("hello from B"))
            // Deleting on this phone names the message by the id the view gave it.
            val chat = groups(a).getJSONObject("chats").getJSONArray(group)
            val id = (0 until chat.length()).map { chat.getJSONObject(it) }.first { it.getString("text") == "hello from B" }.getString("id")
            assertTrue(a.call("delete_group_message", args("group" to group, "id" to id)).getJSONObject("data").getBoolean("deleted"))
            assertFalse(texts(a).contains("hello from B"))
        } finally { a.close(); b.close(); names.forEach { n -> listOf("", "-wal", "-shm").forEach { File(messaging, "$n.db$it").delete() } } }
    }
}
