package org.yapmessenger.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AttachmentHelpersTest {
    @Test fun aFileNameLosesPathAndControlCharacters() {
        assertEquals("etcpasswd", safeFileName("../../etc/passwd"))
        assertEquals("file", safeFileName("///"))
        assertEquals("file", safeFileName(""))
        assertEquals(100, safeFileName("a".repeat(300)).length)
        assertFalse(safeFileName("a\nb\tc<d>:e|f").any { it < ' ' || it in "<>:|" })
        assertEquals("report.pdf", safeFileName("report.pdf"))
    }

    @Test fun onlyAPlainTypeIsPassedToTheOpeningApp() {
        assertEquals("application/pdf", safeMime("application/pdf"))
        assertEquals("audio/mp4", safeMime("audio/mp4"))
        assertEquals("*/*", safeMime(""))
        assertEquals("*/*", safeMime("text/html; charset=x"))
        assertEquals("*/*", safeMime("../x"))
    }

    @Test fun aRefusalIsExplainedHonestly() {
        assertTrue(attachmentFailure("attachment storage is full: the limit of 1024 MB is reached").startsWith("Not sent: your attachment storage is full"))
        assertEquals(BigFilesMessage, attachmentFailure("attachment too big: files are limited to about 256 KB for now"))
        assertTrue(attachmentFailure("something odd").startsWith("The attachment could not be sent"))
    }

    @Test fun lengthsAndSizesReadNaturally() {
        assertEquals("0:07", formatDuration(7_000))
        assertEquals("1:00", formatDuration(60_000))
        assertEquals("0:00", formatDuration(0))
        assertEquals("12 KB", formatBytes(12 * 1024))
        assertEquals("1 B", formatBytes(1))
        assertEquals("5 GB", formatBytes(5L * 1024 * 1024 * 1024))
        assertEquals("1.5 MB", formatBytes(1_572_864))
    }

    @Test fun theLimitChoicesIncludeTheFiveGigabyteStart() {
        assertTrue(AttachmentLimitChoices.contains(5L * 1024 * 1024 * 1024))
        assertEquals(AttachmentLimitChoices.sorted(), AttachmentLimitChoices)
    }

    @Test fun aSmallAttachmentFitsTheEncryptedLimit() {
        // 262,144 encrypted bytes less four 16-byte tags.
        assertEquals(262_144 - 4 * 16, SmallAttachmentMaxBytes)
    }
}
