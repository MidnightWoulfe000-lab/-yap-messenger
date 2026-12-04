package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Test

class DetailsLogicTest {
    private val normal = GroupSettings(independentApproval = true, groupRevoking = true, groupScramble = false, rejectionReview = false, minutes = 5)

    @Test fun windowsReadInFewWords() {
        assertEquals("1 min", windowLabel(1))
        assertEquals("30 min", windowLabel(30))
        assertEquals("1 hour", windowLabel(60))
    }

    @Test fun theSettingsSummaryUsesTheCurrentValues() {
        assertEquals("Admins · 5 min to answer", groupSettingsSummary(normal))
        assertEquals("Admins · 1 hour to answer", groupSettingsSummary(normal.copy(minutes = 60)))
        assertEquals("Collective · removals by vote", groupSettingsSummary(normal.copy(rejectionReview = true)))
        assertEquals("Collective · no removals by vote", groupSettingsSummary(normal.copy(rejectionReview = true, groupRevoking = false)))
    }

    @Test fun theMediaSummaryCountsWhatIsThere() {
        assertEquals("Nothing shared yet", mediaSummary(0, 0))
        assertEquals("1 photo", mediaSummary(1, 0))
        assertEquals("3 photos · 2 files", mediaSummary(3, 2))
        assertEquals("1 file", mediaSummary(0, 1))
    }
}
