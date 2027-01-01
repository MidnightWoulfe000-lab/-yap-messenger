package org.yapmessenger.app

import org.junit.Assert.*
import org.junit.Test

class NotificationsTest {
    /** Two notifications with one number replace each other. Chat alerts number from 1000 up. */
    @Test fun theFixedNotificationIdsAreAllDifferent() {
        val ids = listOf("MeshService.RUNNING_ID", "MeshService.MESSAGE_ID", "WakeService.ID", "ChatAlerts.SUMMARY_ID", "FlareAlerts.ID", "JoinRequestAlert.ID").map {
            val (type, field) = it.split('.')
            Class.forName("org.yapmessenger.app.$type").getDeclaredField(field).apply { isAccessible = true }.getInt(null)
        }
        assertEquals("$ids", ids.size, ids.toSet().size)
    }

    @Test fun anAlertIsDueOnlyWhenACountRisesWhileClosedAndSwitchedOn() {
        assertTrue(alertDue(previous = 1, now = 2, foreground = false, enabled = true))
        assertFalse("never on the first look", alertDue(-1, 5, foreground = false, enabled = true))
        assertFalse("not while Yap is open", alertDue(1, 2, foreground = true, enabled = true))
        assertFalse("not when switched off", alertDue(1, 2, foreground = false, enabled = false))
        assertFalse("not when the count falls or stays", alertDue(3, 3, foreground = false, enabled = true))
    }

    @Test fun onlyChatsWithNewMessagesAlert_andMutedChatsAreSkipped() {
        val before = mapOf("secure:a" to 1, "group:g" to 0)
        val now = mapOf("secure:a" to 2, "group:g" to 1, "secure:b" to 0)
        assertEquals(listOf("group:g", "secure:a"), chatsToAlert(before, now, foreground = false, enabled = true) { false })
        assertEquals(listOf("secure:a"), chatsToAlert(before, now, foreground = false, enabled = true) { it == "group:g" })
        assertTrue(chatsToAlert(null, now, foreground = false, enabled = true) { false }.isEmpty())
        assertTrue(chatsToAlert(before, now, foreground = true, enabled = true) { false }.isEmpty())
        assertTrue(chatsToAlert(before, now, foreground = false, enabled = false) { false }.isEmpty())
        assertTrue("a chat that was read is not an alert", chatsToAlert(now, before, foreground = false, enabled = true) { false }.isEmpty())
    }

    @Test fun muteExpiresAndAnExpiredMuteAlertsAgain() {
        var clock = 1_000L
        val prefs = ChatPrefs(MemoryBacking()) { clock }
        prefs.setMuted(listOf("secure:a"), MuteFor.EightHours)
        prefs.setMuted(listOf("group:g"), MuteFor.Always)
        val before = mapOf("secure:a" to 0, "group:g" to 0, "secure:c" to 0)
        val now = mapOf("secure:a" to 1, "group:g" to 1, "secure:c" to 1)
        assertEquals(listOf("secure:c"), chatsToAlert(before, now, false, true) { prefs.isMuted(it) })
        clock += MuteFor.EightHours.millis + 1
        assertEquals(listOf("secure:a", "secure:c"), chatsToAlert(before, now, false, true) { prefs.isMuted(it) })
    }

    @Test fun textOffNeverRevealsContentOrSender() {
        assertEquals("New message", alertBody(1, showText = false, text = "secret", sender = "Sam"))
        assertEquals("3 new messages", alertBody(3, showText = false, text = "secret", sender = "Sam"))
        assertEquals("New message", alertBody(1, showText = true, text = null, sender = null))
    }

    @Test fun textOnShowsTheLastMessageAndTheGroupSender() {
        assertEquals("see you at 6", alertBody(2, showText = true, text = "see you at 6", sender = null))
        assertEquals("Sam: see you at 6", alertBody(2, showText = true, text = "see you at 6", sender = "Sam"))
        assertEquals("Photo", alertBody(1, showText = true, text = attachmentLabel(1), sender = null))
        assertEquals("Voice note", attachmentLabel(2))
        assertEquals("File", attachmentLabel(3))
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
