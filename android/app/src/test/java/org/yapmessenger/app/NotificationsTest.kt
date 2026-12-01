package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class NotificationsTest {
    @Test fun anAlertIsDueOnlyWhenACountRisesWhileClosedAndSwitchedOn() {
        assertTrue(alertDue(previous = 1, now = 2, foreground = false, enabled = true))
        assertFalse("never on the first look", alertDue(-1, 5, foreground = false, enabled = true))
        assertFalse("not while Yap is open", alertDue(1, 2, foreground = true, enabled = true))
        assertFalse("not when switched off", alertDue(1, 2, foreground = false, enabled = false))
        assertFalse("not when the count falls or stays", alertDue(3, 3, foreground = false, enabled = true))
    }

    private fun group(member: Boolean, vararg requests: GroupRequest) = SecureGroup("g", 3, member, requests = requests.toList())

    @Test fun onlyRequestsThisPhoneCanStillActOnAreCounted() {
        val open = GroupRequest("p1", "c1", "s", 0, approvedByMe = false, mine = false)
        val done = GroupRequest("p2", "c2", "s", 1, approvedByMe = true, mine = false)
        val own = GroupRequest("p3", "c3", "s", 0, approvedByMe = false, mine = true)
        assertEquals(1, actionableJoinRequests(listOf(group(true, open, done, own))))
        assertEquals(0, actionableJoinRequests(listOf(group(false, open))))
        assertEquals(2, actionableJoinRequests(listOf(group(true, open), group(true, open))))
    }
}
