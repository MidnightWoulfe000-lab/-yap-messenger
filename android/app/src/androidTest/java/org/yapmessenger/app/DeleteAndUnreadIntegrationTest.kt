package org.yapmessenger.app

import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

/** The local-only delete, clear and group-read operations reach the native endpoint and leave a working view. */
class DeleteAndUnreadIntegrationTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val messaging get() = File(context.noBackupFilesDir, "messaging")

    @Test fun deletingClearingAndMarkingReadWorkOnThisPhoneOnly() {
        val name = "del-${UUID.randomUUID()}"
        val repo = EndpointRepository(messaging, KeystoreDatabaseKeys(context), name)
        try {
            repo.open()
            repo.call("delete_message", JSONObject().put("contact", "nobody").put("ui_id", 1))
            repo.call("clear_chat", JSONObject().put("contact", "nobody"))
            repo.call("clear_group_chat", JSONObject().put("group", "nogroup"))
            repo.call("mark_group_read", JSONObject().put("group", "nogroup"))
            val deleted = repo.call("delete_group_message", JSONObject().put("group", "nogroup").put("id", "x"))
            assertFalse(deleted.getJSONObject("data").getBoolean("deleted"))
            val groups = repo.call("view").getJSONObject("view").getJSONObject("groups")
            assertNotNull(groups.optJSONObject("unread"))
        } finally { repo.close(); listOf("", "-wal", "-shm").forEach { File(messaging, "$name.db$it").delete() } }
    }
}
