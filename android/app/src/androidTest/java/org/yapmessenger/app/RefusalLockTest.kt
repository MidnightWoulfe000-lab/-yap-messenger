package org.yapmessenger.app

import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.UUID

/** A refusal by the endpoint (a code that is not a code) must not lock the identity. */
class RefusalLockTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun aRefusedOperationLeavesTheIdentityOpenAndTheNextCallWorks() {
        val name = "refusal-${UUID.randomUUID()}"
        val repo = EndpointRepository(File(context.noBackupFilesDir, "messaging"), KeystoreDatabaseKeys(context), name)
        try {
            repo.open()
            val refused = runCatching { repo.call("scan", JSONObject().put("qr", "yap:v2:not-a-code").put("name", "x")) }
            assertTrue(refused.exceptionOrNull() is Refusal)
            assertFalse("a refusal must not lock the identity", repo.locked)
            assertTrue(repo.call("view").getJSONObject("view").getString("identity").isNotEmpty())
        } finally {
            repo.close()
            listOf("", "-wal", "-shm").forEach { File(context.noBackupFilesDir, "messaging/$name.db$it").delete() }
            File(context.noBackupFilesDir, "messaging/$name.key").delete()
        }
    }
}
