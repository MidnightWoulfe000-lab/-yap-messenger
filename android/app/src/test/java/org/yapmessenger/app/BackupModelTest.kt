package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.security.SecureRandom

class BackupModelTest {
    @get:Rule val folder = TemporaryFolder()

    // ---- the two files (spec 6.1)

    @Test fun offDeletesBothFilesAndStrictAndEasyReplaceEachOther() {
        val files = BackupFiles(folder.newFolder())
        files.writeStrict(ByteArray(40) { 7 })
        files.writeEasy(ByteArray(40) { 9 })
        assertTrue(files.strictExists() && files.easy.exists())
        files.deleteEasy()                       // Strict turned on removes the Easy file ...
        assertTrue(files.strictExists() && !files.easy.exists())
        files.writeEasy(ByteArray(8))
        files.deleteStrict()                     // ... and the reverse
        assertTrue(files.easy.exists() && !files.strictExists())
        files.writeStrict(ByteArray(8))
        files.deleteBoth()                       // Off
        assertFalse(files.strictExists() || files.easy.exists())
    }

    @Test fun theFilesHaveTheNamesTheRulesInclude() {
        val files = BackupFiles(folder.newFolder())
        assertEquals("yap-profile-backup-v1.ybs", files.strict.name)
        assertEquals("yap-profile-backup-v1.ybk", files.easy.name)
        assertEquals("backup", files.strict.parentFile!!.name)
    }

    @Test fun aSealedFileIsSwappedInWithoutLeavingATempFile() {
        val files = BackupFiles(folder.newFolder())
        files.writeStrict(byteArrayOf(1, 2, 3))
        files.writeStrict(byteArrayOf(4, 5, 6, 7))
        assertEquals(listOf<Byte>(4, 5, 6, 7), files.strictBytes()!!.toList())
        assertEquals(listOf(files.strict.name), files.directory.list()!!.toList())
    }

    @Test fun theStartUpSweepRemovesAReadableCopyLeftByAKilledBackup() {
        val files = BackupFiles(folder.newFolder())
        assertFalse(files.sweep())
        files.writeEasy(ByteArray(100) { 1 })
        assertTrue(files.sweep())
        assertFalse(files.easy.exists())
        files.writeStrict(ByteArray(10))
        files.sweep()
        assertTrue("the sealed file is not touched by the sweep", files.strictExists())
    }

    @Test fun anOversizedOrEmptySealedFileIsNotRead() {
        val files = BackupFiles(folder.newFolder())
        files.writeStrict(ByteArray(0))
        assertNull(files.strictBytes())
    }

    // ---- the transport admission rule (spec 5.1)

    @Test fun easyIsOfferedOnlyFromAndroid12() {
        assertFalse(BackupAdmission.easyOffered(26)); assertFalse(BackupAdmission.easyOffered(28)); assertFalse(BackupAdmission.easyOffered(30))
        assertTrue(BackupAdmission.easyOffered(31)); assertTrue(BackupAdmission.easyOffered(35))
    }

    @Test fun theReadableCopyIsMadeOnlyWhenTheRunAdvertisesEncryptionAndIsNotATransfer() {
        val encrypted = BackupAdmission.FLAG_CLIENT_SIDE_ENCRYPTION
        val transfer = BackupAdmission.FLAG_DEVICE_TO_DEVICE
        assertTrue(BackupAdmission.easyRun(31, encrypted))
        assertTrue(BackupAdmission.easyRun(35, encrypted))
        assertFalse("no encryption flag", BackupAdmission.easyRun(34, 0))
        assertFalse("a phone to phone transfer", BackupAdmission.easyRun(34, transfer))
        assertFalse("a transfer that also says encrypted", BackupAdmission.easyRun(34, encrypted or transfer))
        assertFalse("Android 11 and older", BackupAdmission.easyRun(30, encrypted))
        assertFalse(BackupAdmission.easyRun(26, encrypted))
    }

    // ---- the recovery code check (spec 5.2)

    private val code = (1..16).joinToString("-") { "G${it.toString(16).uppercase().padStart(3, '0')}" }

    @Test fun twoDifferentGroupsAreAskedForInOrder() {
        val random = SecureRandom()
        repeat(500) {
            val picked = RecoveryQuiz.pick(random)
            assertEquals(2, picked.size)
            assertTrue(picked[0] < picked[1])
            assertTrue(picked.all { it in 1..16 })
        }
    }

    @Test fun theTypedGroupsMustBeTheOnesAtThoseNumbers() {
        assertEquals(16, RecoveryQuiz.groups(code).size)
        assertTrue(RecoveryQuiz.matches(code, listOf(3, 12), listOf("G003", "g00c")))
        assertTrue("stray spaces and case are ignored", RecoveryQuiz.matches(code, listOf(3, 12), listOf(" g003 ", "G00C")))
        assertFalse(RecoveryQuiz.matches(code, listOf(3, 12), listOf("G003", "G00D")))
        assertFalse("swapped", RecoveryQuiz.matches(code, listOf(3, 12), listOf("G00C", "G003")))
        assertFalse("wrong count", RecoveryQuiz.matches(code, listOf(3, 12), listOf("G003")))
        assertFalse("nothing asked", RecoveryQuiz.matches(code, emptyList(), emptyList()))
        assertFalse("number out of range", RecoveryQuiz.matches(code, listOf(3, 17), listOf("G003", "G011")))
    }

    // ---- chat settings travel as the engine's shapes

    private fun prefs(now: Long, backing: PrefsBacking = MemoryBacking()) = ChatPrefs(backing) { now }

    @Test fun settingsExportAsEngineReferencesAndComeBackOnANewPhone() {
        val old = prefs(1_000)
        old.setPinned(listOf("secure:aa11", "group:Grp1"), true)
        old.setArchived(listOf("secure:bb22"), true)
        old.setMuted(listOf("secure:cc33"), MuteFor.Always)
        old.setMuted(listOf("group:Grp1"), MuteFor.OneWeek)
        old.saveTab(null, "Family", listOf("secure:aa11", "group:Grp1"))
        val json = BackupSettingsCodec.export(old, now = 1_000)
        assertEquals(JSONObject().put("kind", "friend").put("id", "aa11").toString(), json.getJSONArray("pins").getJSONObject(0).toString())
        assertEquals("group", json.getJSONArray("pins").getJSONObject(1).getString("kind"))
        val mutes = json.getJSONArray("mutes")
        assertEquals(2, mutes.length())
        val always = (0 until 2).map { mutes.getJSONObject(it) }.first { it.getJSONObject("chat").getString("id") == "cc33" }
        assertTrue("always is null", always.isNull("until"))

        val fresh = prefs(2_000)
        BackupSettingsCodec.apply(json, fresh)
        assertEquals(listOf("secure:aa11", "group:Grp1"), fresh.pinnedIds())
        assertTrue(fresh.isArchived("secure:bb22"))
        assertTrue(fresh.isMuted("secure:cc33", now = Long.MAX_VALUE - 1))
        assertTrue(fresh.isMuted("group:Grp1", now = 1_500))
        assertEquals(listOf(ChatTab(fresh.customTabs().single().id, "Family", listOf("secure:aa11", "group:Grp1"))), fresh.customTabs())
    }

    @Test fun aMuteThatHasEndedIsNotSaved() {
        val old = prefs(1_000)
        old.setMuted(listOf("secure:aa11"), MuteFor.EightHours)
        val later = 1_000 + MuteFor.EightHours.millis + 1
        assertEquals(0, BackupSettingsCodec.export(old, now = later).getJSONArray("mutes").length())
    }

    @Test fun anUnknownChatKindIsIgnoredWhenApplying() {
        val settings = JSONObject().put("pins", JSONArray().put(JSONObject().put("kind", "thing").put("id", "x")).put(JSONObject().put("kind", "friend").put("id", "ok")))
        val fresh = prefs(0)
        BackupSettingsCodec.apply(settings, fresh)
        assertEquals(listOf("secure:ok"), fresh.pinnedIds())
        BackupSettingsCodec.apply(null, fresh)
    }

    // ---- what the engine view says

    @Test fun theBackupViewIsReadForRestoredFriendsReturningGroupsAndAMove() {
        val view = JSONObject("""{"moved":null,"key_held":true,"counter":4,
            "restored":[{"id":"aa","name":"Ravi","needs_scan":false,"phase":"awaiting_bootstrap"},{"id":"bb","name":"Mo","needs_scan":true,"phase":"needs_scan"}],
            "returning":[{"group":"G1","name":"Run club","status":"waiting"}]}""")
        val parsed = BackupView.parse(view)
        assertFalse(parsed.moved)
        assertTrue(parsed.keyHeld)
        assertEquals(setOf("aa", "bb"), parsed.restoredFriends.keys)
        assertTrue(parsed.restoredFriends.getValue("bb").needsScan)
        assertEquals(ReturningGroupView("G1", "Run club", "waiting"), parsed.returning.single())
        assertTrue(BackupView.parse(JSONObject("""{"moved":{"epoch":2,"at":5}}""")).moved)
        assertEquals(BackupView(), BackupView.parse(null))
    }

    @Test fun aGroupReturnIsFinishedOnlyWhenItLeavesTheListAndIsNowAnOrdinaryGroup() {
        val a = ReturningGroupView("G1", "A", "waiting"); val b = ReturningGroupView("G2", "B", "waiting")
        assertEquals(listOf("G1"), finishedReturns(listOf(a, b), listOf(b), setOf("G1")))
        assertTrue("still returning", finishedReturns(listOf(a), listOf(a), setOf("G1")).isEmpty())
        assertTrue("left the list but is not a group the person is in", finishedReturns(listOf(a), emptyList(), emptySet()).isEmpty())
        assertTrue(finishedReturns(emptyList(), listOf(a), setOf("G1")).isEmpty())
    }

    // ---- words

    @Test fun theWordsNeverPromiseABackupExistsAnywhere() {
        val all = listOf(BackupWords.handed(0), BackupWords.handed(1_000, now = 61_000), BackupWords.written(0), BackupWords.written(1_000, now = 3_700_000),
            BackupWords.friendLine(false), BackupWords.friendLine(true), BackupWords.groupLine("waiting"), BackupWords.groupLine("may_have_changed"),
            BackupWords.groupLine("in_person"), BackupWords.MOVED_TITLE, BackupWords.MOVED_BODY)
        all.forEach { line ->
            val text = line.lowercase()
            assertFalse(line, "safe" in text || "backed up" in text || "delivered" in text)
        }
        assertEquals("Waiting to reconnect", BackupWords.friendLine(false))
        assertEquals("Scan to reconnect", BackupWords.friendLine(true))
        assertEquals("Waiting for members", BackupWords.groupLine("waiting"))
        assertEquals("This group may have changed. Ask a member.", BackupWords.groupLine("may_have_changed"))
        assertEquals("Yap handed a file to Android 1 minute ago", BackupWords.handed(1_000, now = 61_000))
        assertEquals("Yap has not handed a file to Android yet", BackupWords.handed(0))
    }

    @Test fun anAbandonedPendingRestoreExpiresAfterFourteenDays() {
        val day = 24L * 60 * 60 * 1000
        assertFalse(PendingRestore.expired(0, 13 * day))
        assertFalse(PendingRestore.expired(0, 14 * day))
        assertTrue(PendingRestore.expired(0, 14 * day + 1))
    }

    @Test fun theModeIsReadFromItsKeyAndUnknownMeansOff() {
        assertEquals(BackupMode.Easy, BackupMode.of("easy"))
        assertEquals(BackupMode.Strict, BackupMode.of("strict"))
        assertEquals(BackupMode.Off, BackupMode.of("other"))
        assertEquals(BackupMode.Off, BackupMode.of(null))
    }
}
