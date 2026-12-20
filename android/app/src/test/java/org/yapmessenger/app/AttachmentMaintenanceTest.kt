package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Test

class AttachmentMaintenanceTest {
    @Test fun callsTheMaintenanceOperationEachTime() {
        var calls = 0
        maintainAttachments { calls++ }
        maintainAttachments { calls++ }
        assertEquals(2, calls)
    }

    @Test fun anErrorIsIgnoredSoSendingIsNeverBlocked() {
        var calls = 0
        maintainAttachments { calls++; throw IllegalStateException("disk") }
        maintainAttachments { calls++ }
        assertEquals(2, calls)
    }
}
