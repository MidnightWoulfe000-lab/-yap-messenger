package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Test

/** The line under a real group's name comes from the log's member count, never from sample text. */
class GroupSubtitleTest {
    @Test fun countsAndEncryption() {
        assertEquals("3 members · End-to-end encrypted", groupSubtitle(3, true))
        assertEquals("1 member · End-to-end encrypted", groupSubtitle(1, true))
    }

    @Test fun anUnknownCountIsLeftOutNotInvented() {
        assertEquals("End-to-end encrypted", groupSubtitle(null, true))
    }

    @Test fun aPhoneThatIsNotAMemberSaysSo() {
        assertEquals("2 members · You are not a member", groupSubtitle(2, false))
    }
}
