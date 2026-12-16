package org.yapmessenger.app

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

/*
 * Screens and controls for profile backup (stage 4 of docs/proposals/profile-backup-spec-v1.md): the Backup page under
 * Data & storage, the first-run restore question, the lock shown on a phone that has moved, and the prompt after a group return.
 * The words say what Yap did. They never say a backup is safe, finished or held by anyone (spec 2, rule 5).
 */

/** What the Backup page and the prompt need from the app. Reads may be Compose state; every change goes through the model. */
internal interface BackupControls {
    val mode: BackupMode
    val easyOffered: Boolean
    val lastHanded: Long
    val lastWritten: Long
    val problem: String
    val freshPrompt: Boolean
    fun dismissFreshPrompt()
    /** Asks for the app lock again, when it is on, before a sensitive step (spec 6.4). Goes straight on when it is off. */
    fun requireLock(title: String, then: () -> Unit)
    fun newCode(done: (String?) -> Unit)
    fun checkCode(code: String, done: (String?) -> Unit)
    fun turnOnEasy(done: (String?) -> Unit)
    fun turnOnStrict(code: String, done: (String?) -> Unit)
    fun turnOff(done: (String?) -> Unit)
    fun backUpNow(done: (String?) -> Unit)
}

/** Used by previews and tests that have no model. */
internal object NoBackupControls : BackupControls {
    override val mode = BackupMode.Off
    override val easyOffered = true
    override val lastHanded = 0L
    override val lastWritten = 0L
    override val problem = ""
    override val freshPrompt = false
    override fun dismissFreshPrompt() {}
    override fun requireLock(title: String, then: () -> Unit) = then()
    override fun newCode(done: (String?) -> Unit) = done("ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789-ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345-6789")
    override fun checkCode(code: String, done: (String?) -> Unit) = done(null)
    override fun turnOnEasy(done: (String?) -> Unit) = done(null)
    override fun turnOnStrict(code: String, done: (String?) -> Unit) = done(null)
    override fun turnOff(done: (String?) -> Unit) = done(null)
    override fun backUpNow(done: (String?) -> Unit) = done(null)
}

/** The real controls: the model does the work on its worker, the preferences keep the person's choice. */
internal class SecureBackupControls(context: Context, private val secure: SecureModel, private val appLock: AppLock?) : BackupControls {
    private val prefs = BackupPrefs(context)
    /** Bumped when something changed, so the page reads the preferences again. */
    private var version by mutableIntStateOf(0)
    private fun <T> read(value: () -> T): T { version; return value() }
    override val mode get() = read { prefs.mode }
    override val easyOffered get() = BackupAdmission.easyOffered(Build.VERSION.SDK_INT)
    override val lastHanded get() = read { prefs.lastHandedToAndroid }
    override val lastWritten get() = read { prefs.lastWritten }
    override val problem get() = read { prefs.lastProblem }
    override val freshPrompt get() = secure.backupFreshPrompt
    override fun dismissFreshPrompt() = secure.dismissFreshBackupPrompt()
    override fun requireLock(title: String, then: () -> Unit) { appLock?.confirm(title, then) ?: then() }
    override fun newCode(done: (String?) -> Unit) = secure.backupNewCode(done)
    override fun checkCode(code: String, done: (String?) -> Unit) = secure.backupCheckCode(code, done)
    private fun changed(done: (String?) -> Unit): (String?) -> Unit = { problem -> version++; done(problem) }
    override fun turnOnEasy(done: (String?) -> Unit) = secure.backupTurnOnEasy(changed(done))
    override fun turnOnStrict(code: String, done: (String?) -> Unit) = secure.backupTurnOnStrict(code, changed(done))
    override fun turnOff(done: (String?) -> Unit) = secure.backupTurnOff(changed(done))
    override fun backUpNow(done: (String?) -> Unit) = secure.backupNow(changed(done))
}

private enum class BackupStep { Overview, EasyInfo, StrictCode, StrictQuiz }

/** The Backup page: choose Off, Easy or Strict, see what Yap last did, back up now. Opens only after the app lock, if it is on. */
@Composable
internal fun BackupPage(controls: BackupControls, back: () -> Unit) {
    var unlocked by remember { mutableStateOf(false) }
    var step by remember { mutableStateOf(BackupStep.Overview) }
    var working by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }          // never saved: not rememberSaveable, never logged
    var numbers by remember { mutableStateOf(listOf(1, 2)) }
    var typedA by remember { mutableStateOf("") }
    var typedB by remember { mutableStateOf("") }
    var confirmOff by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { controls.requireLock("Open backup settings") { unlocked = true } }
    // Leaving the page throws the code away.
    DisposableEffect(Unit) { onDispose { code = "" } }
    val context = LocalContext.current
    val saveCode = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) runCatching { context.contentResolver.openOutputStream(uri)?.use { it.write(("Yap recovery code\n$code\n").toByteArray()) } }
    }
    fun finished(problem: String?, ok: String) { working = false; message = problem ?: ok; if (problem == null) { step = BackupStep.Overview; code = ""; typedA = ""; typedB = "" } }
    BackHandlerFor(step != BackupStep.Overview) { step = BackupStep.Overview; code = "" }
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk)) {
        YapSheetStageHeader("Backup", { if (step == BackupStep.Overview) back() else { step = BackupStep.Overview; code = "" } })
        YapSheetSurface {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 22.dp, vertical = 4.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)
            ) {
                if (!unlocked) {
                    YapSheetInfoBanner("Backup settings are kept behind your app lock, because a backup holds the key to your identity.")
                    YapSheetPrimaryButton("Unlock", { controls.requireLock("Open backup settings") { unlocked = true } }, icon = Icons.Outlined.Fingerprint)
                } else when (step) {
                    BackupStep.Overview -> {
                        YapSheetInfoBanner(
                            "A backup holds your profile, your friends and their names, a short record of each group you are in, and a few chat settings. " +
                                "It never holds messages. On a new phone, every chat starts fresh.",
                            icon = Icons.Outlined.Backup
                        )
                        val mode = controls.mode
                        if (mode != BackupMode.Off) {
                            YapSheetSectionLabel("What Yap did")
                            if (mode == BackupMode.Easy) {
                                Text(BackupWords.handed(controls.lastHanded), color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge)
                                Text("Easy is on. Android decides when and whether to back up. Yap only hands Android a file when Android asks for one.",
                                    color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                            } else {
                                Text(BackupWords.written(controls.lastWritten), color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge)
                                Text("Strict is on. The file is sealed on this phone with your recovery code. Android decides when and whether to copy it to its own backup.",
                                    color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                            }
                            if (controls.problem.isNotEmpty()) YapSheetInfoBanner("Backup has not worked since it last succeeded: ${controls.problem}", icon = Icons.Outlined.ErrorOutline, danger = true)
                            YapSheetPrimaryButton(if (mode == BackupMode.Easy) "Ask Android to back up now" else "Back up now", {
                                controls.requireLock("Back up now") { working = true; message = ""; controls.backUpNow { finished(it, if (mode == BackupMode.Easy) "Yap asked Android to run a backup. Android decides when." else "Yap saved a fresh sealed file and read it back.") } }
                            }, enabled = !working, icon = Icons.Outlined.Backup)
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                        }
                        YapSheetSectionLabel(if (mode == BackupMode.Off) "Choose how Yap saves your profile" else "Change how Yap saves it")
                        Column {
                            ModeRow("Off", "Yap keeps no backup file.", Icons.Outlined.CloudOff, selected = mode == BackupMode.Off,
                                onClick = { if (mode != BackupMode.Off) confirmOff = true })
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            ModeRow("Easy", if (controls.easyOffered) "Android's own encrypted backup, locked by your screen lock. Nothing to remember."
                                else "Needs Android 12 or later. Use Strict on this phone.", Icons.Outlined.CloudQueue, selected = mode == BackupMode.Easy,
                                enabled = controls.easyOffered, onClick = { if (mode != BackupMode.Easy) step = BackupStep.EasyInfo })
                            HorizontalDivider(color = YapSheetPalette.SheetDivider)
                            ModeRow("Strict", "A recovery code only you hold seals the file. Lose the code and the backup cannot be opened.", Icons.Outlined.Key, selected = mode == BackupMode.Strict,
                                onClick = {
                                    if (mode != BackupMode.Strict) controls.requireLock("Show a recovery code") {
                                        working = true; message = ""
                                        controls.newCode { made -> working = false; if (made == null) message = "Yap could not make a recovery code." else { code = made; step = BackupStep.StrictCode } }
                                    }
                                })
                        }
                        if (working) LinearProgressIndicator(Modifier.fillMaxWidth(), color = YapSheetPalette.PillActiveText)
                    }
                    BackupStep.EasyInfo -> {
                        YapSheetSectionLabel("Easy, in plain words")
                        Text(
                            "Easy hands a file to Android's own backup. Android locks it with a key that depends on this phone's screen lock, which Google cannot read. Yap adds no key of its own.",
                            color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge
                        )
                        Bullet("Android decides when and whether a backup runs. Yap shows the last time it handed Android a file, never that a backup finished.")
                        Bullet("While Android runs a backup, a readable copy of your backup file exists on this phone for a moment. If Yap is stopped in the middle, it stays until Yap next starts. Yap cannot make sure no trace stays on this phone's storage.")
                        Bullet("The protection is only as strong as your screen lock. A short PIN is weak.")
                        Bullet("If this phone's backup is not locked by your screen lock, Yap hands Android nothing for Easy.")
                        YapSheetPrimaryButton("Turn on Easy", {
                            controls.requireLock("Turn on Easy backup") { working = true; message = ""; controls.turnOnEasy { finished(it, "Easy is on. Yap deleted any sealed file it had made.") } }
                        }, enabled = !working, icon = Icons.Outlined.CloudQueue)
                    }
                    BackupStep.StrictCode -> {
                        YapSheetSectionLabel("Your recovery code")
                        Text("Write this down or save it as a file. Yap shows it once and does not keep it. Without it, this backup cannot be opened.",
                            color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge)
                        CodeGrid(code)
                        Text(
                            "Yap does keep a key made from the code, protected on this phone like your identity, so it can write later backups. It is deleted when you turn backup off, and a restore never carries it to a new phone.",
                            color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium
                        )
                        OutlinedButton(
                            onClick = { saveCode.launch("yap-recovery-code.txt") },
                            shape = YapShapes.Medium, border = BorderStroke(1.dp, YapSheetPalette.SheetBorder),
                            colors = ButtonDefaults.outlinedButtonColors(contentColor = YapSheetPalette.SheetInk),
                            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        ) { Text("Save as a file") }
                        YapSheetPrimaryButton("I have saved it", { numbers = RecoveryQuiz.pick(); typedA = ""; typedB = ""; step = BackupStep.StrictQuiz }, icon = Icons.Outlined.Check)
                    }
                    BackupStep.StrictQuiz -> {
                        YapSheetSectionLabel("Check you have it")
                        Text("Type group ${numbers[0]} and group ${numbers[1]} of your code. Each group is four characters.", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge)
                        YapSheetField("Group ${numbers[0]}", typedA, { typedA = it.take(8) }, placeholder = "XXXX")
                        YapSheetField("Group ${numbers[1]}", typedB, { typedB = it.take(8) }, placeholder = "XXXX")
                        val right = RecoveryQuiz.matches(code, numbers, listOf(typedA, typedB))
                        if (typedA.isNotBlank() && typedB.isNotBlank() && !right) Text("Those groups do not match the code. Check them against what you saved.", color = YapSheetPalette.SheetDanger, style = MaterialTheme.typography.bodyMedium)
                        YapSheetPrimaryButton("Turn on Strict", {
                            controls.requireLock("Turn on Strict backup") { working = true; message = ""; controls.turnOnStrict(code) { finished(it, "Strict is on. Yap saved a sealed file on this phone and deleted the Easy file, if there was one.") } }
                        }, enabled = right && !working, icon = Icons.Outlined.Key)
                    }
                }
                if (message.isNotEmpty()) Text(message, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                Spacer(Modifier.height(24.dp))
            }
        }
    }
    if (confirmOff) AlertDialog(
        onDismissRequest = { confirmOff = false },
        containerColor = YapSheetPalette.SheetWhite, titleContentColor = YapSheetPalette.SheetInk, textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Turn backup off?") },
        text = { Text("Yap deletes its backup file and its backup key from this phone. It cannot delete copies that Android or Google may already hold.") },
        confirmButton = {
            TextButton(onClick = {
                confirmOff = false
                controls.requireLock("Turn backup off") { working = true; message = ""; controls.turnOff { finished(it, "Backup is off. Yap deleted both backup files and the key from this phone.") } }
            }) { Text("Turn off", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton(onClick = { confirmOff = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
}

@Composable
private fun BackHandlerFor(enabled: Boolean, action: () -> Unit) = androidx.activity.compose.BackHandler(enabled = enabled, onBack = action)

@Composable
private fun ModeRow(title: String, subtitle: String, icon: androidx.compose.ui.graphics.vector.ImageVector, selected: Boolean, enabled: Boolean = true, onClick: () -> Unit) {
    YapSheetActionRow(
        title = title, subtitle = subtitle, icon = icon,
        iconTint = if (selected) YapSheetPalette.PillActiveText else YapSheetPalette.SheetInk,
        titleColor = if (enabled) YapSheetPalette.SheetInk else YapSheetPalette.SheetMuted,
        trailing = if (selected) ({ Icon(Icons.Outlined.Check, contentDescription = "Selected", tint = YapSheetPalette.PillActiveText) }) else null,
        onClick = if (enabled) onClick else null
    )
}

@Composable
private fun Bullet(text: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("•", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
        Text(text, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
    }
}

/** The 16 groups of four, four to a row, numbered so the check can ask for two of them. */
@Composable
private fun CodeGrid(code: String) {
    val groups = RecoveryQuiz.groups(code)
    FormCard {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.semantics { contentDescription = "Your recovery code, 16 groups of four characters" }) {
            groups.chunked(4).forEachIndexed { row, items ->
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    items.forEachIndexed { i, group ->
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("${row * 4 + i + 1}", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelSmall)
                            Text(group, color = YapSheetPalette.SheetInk, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.titleMedium)
                        }
                    }
                }
            }
        }
    }
}

/** The first-run question on an empty phone that has a backup waiting (spec 7). Shown before anything is made on this phone. */
@Composable
internal fun RestoreScreen(
    offer: RestoreOffer, working: Boolean, error: String,
    inspectStrict: (String, (BackupPreview?, String) -> Unit) -> Unit,
    checkCode: (String, (String?) -> Unit) -> Unit,
    restoreEasy: () -> Unit, restoreStrict: (String) -> Unit, startFresh: () -> Unit
) {
    var chosen by remember { mutableStateOf(if (offer.easy != null && !offer.strictFile) RestoreSource.Easy else if (offer.easy == null) RestoreSource.Strict else null) }
    var code by remember { mutableStateOf("") }
    var preview by remember { mutableStateOf<BackupPreview?>(null) }
    var problem by remember { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    DisposableEffect(Unit) { onDispose { code = "" } }
    val shown = if (chosen == RestoreSource.Easy) offer.easy else preview
    Column(Modifier.fillMaxSize().background(YapSheetPalette.StageInk).statusBarsPadding().displayCutoutPadding().imePadding()) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 28.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Text(if (shown != null) "Restore this Yap?" else "Restore your Yap", style = MaterialTheme.typography.headlineMedium, color = YapSheetPalette.StageText)
            if (shown != null) {
                Text(
                    "A backup with ${count(shown.friends, "friend")} and ${count(shown.groups, "group")}, made ${BackupWords.ago(shown.createdAt, System.currentTimeMillis())}.",
                    color = YapSheetPalette.StageText, style = MaterialTheme.typography.bodyLarge
                )
                Text(
                    "Messages are not in a backup, so every chat starts fresh and shows “Waiting to reconnect” until your friend's phone answers. " +
                        "Friends you added after this backup are not in it. You will need to add them again, in person. " +
                        "Your old phone, if it still has Yap, will lock itself once friends hear about this one.",
                    color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodyMedium
                )
                if (working) LinearProgressIndicator(Modifier.fillMaxWidth(), color = Lime)
                if (error.isNotEmpty()) Text(error, color = Coral, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                YapSheetPrimaryButton("Restore", { if (chosen == RestoreSource.Easy) restoreEasy() else restoreStrict(code) }, enabled = !working, icon = Icons.Outlined.Restore)
            } else if (chosen == null) {
                Text("Yap found a backup on this phone. Choose how to open it.", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodyLarge)
                if (offer.easy != null) YapSheetPrimaryButton("Restore from Android's backup", { chosen = RestoreSource.Easy }, icon = Icons.Outlined.CloudDownload)
                if (offer.strictFile) YapSheetPrimaryButton("Restore with my recovery code", { chosen = RestoreSource.Strict }, icon = Icons.Outlined.Key)
            } else {
                Text("Type your 64-character recovery code. Capitals and hyphens do not matter.", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodyLarge)
                YapSheetField("Recovery code", code, { code = it.take(80); problem = "" }, placeholder = "XXXX-XXXX-XXXX-…", singleLine = false, maxLines = 4)
                if (problem.isNotEmpty()) Text(problem, color = Coral, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                YapSheetPrimaryButton("Open the backup", {
                    checking = true; problem = ""
                    checkCode(code) { typo ->
                        if (typo != null) { checking = false; problem = typo }
                        else inspectStrict(code) { p, why -> checking = false; if (p != null) preview = p else problem = why }
                    }
                }, enabled = code.isNotBlank() && !checking, icon = Icons.Outlined.LockOpen)
            }
            HorizontalDivider(color = YapSheetPalette.StageMuted.copy(alpha = 0.3f))
            TextButton(onClick = startFresh, enabled = !working, modifier = Modifier.heightIn(min = 48.dp)) {
                Text("Start fresh instead", color = Lime, fontWeight = FontWeight.SemiBold)
            }
            Text("Starting fresh deletes the waiting backup from this phone.", color = YapSheetPalette.StageMuted, style = MaterialTheme.typography.bodySmall)
        }
        Spacer(Modifier.fillMaxWidth().windowInsetsBottomHeight(WindowInsets.navigationBars))
    }
}

private fun count(n: Int, word: String) = "$n $word${if (n == 1) "" else "s"}"

/** Shown instead of the app on a phone that heard a newer phone took over this identity (spec 11.3). Nothing works here any more. */
@Composable
internal fun MovedScreen() {
    val context = LocalContext.current
    var confirm by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxSize().background(YapSheetPalette.StageInk).statusBarsPadding().displayCutoutPadding().navigationBarsPadding().padding(28.dp),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center
    ) {
        Icon(Icons.Outlined.PhonelinkErase, contentDescription = null, tint = Lime, modifier = Modifier.size(44.dp))
        Spacer(Modifier.height(18.dp))
        Text(BackupWords.MOVED_TITLE, style = MaterialTheme.typography.headlineSmall, color = YapSheetPalette.StageText, textAlign = TextAlign.Center)
        Spacer(Modifier.height(8.dp))
        Text(BackupWords.MOVED_BODY, style = MaterialTheme.typography.bodyMedium, color = YapSheetPalette.StageMuted, textAlign = TextAlign.Center)
        Spacer(Modifier.height(8.dp))
        Text("Yap does not erase anything on its own. You can erase this phone's Yap data when you are ready.", style = MaterialTheme.typography.bodySmall, color = YapSheetPalette.StageMuted, textAlign = TextAlign.Center)
        Spacer(Modifier.height(28.dp))
        YapSheetPrimaryButton("Erase this phone's Yap data", { confirm = true }, icon = Icons.Outlined.DeleteForever)
    }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        containerColor = YapSheetPalette.SheetWhite, titleContentColor = YapSheetPalette.SheetInk, textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Erase Yap data on this phone?") },
        text = { Text("This removes everything Yap keeps here and closes the app. It cannot be undone. Your Yap on the other phone is not affected.") },
        confirmButton = {
            TextButton(onClick = { confirm = false; context.getSystemService(ActivityManager::class.java)?.clearApplicationUserData() }) {
                Text("Erase", color = YapSheetPalette.SheetDanger, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) } }
    )
}

/** After a group return finished: a prompt only. It writes nothing and promises nothing about older backups (spec 17, stage 4). */
@Composable
internal fun FreshBackupPrompt(mode: BackupMode, dismiss: () -> Unit, openBackup: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        containerColor = YapSheetPalette.SheetWhite, titleContentColor = YapSheetPalette.SheetInk, textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Make a fresh backup?") },
        text = {
            Text(
                if (mode == BackupMode.Off) "You are back in a group. A backup made now would include it. Backup is off; you can turn it on under Data & storage."
                else "You are back in a group. A backup made now would include it. Yap does not do this on its own."
            )
        },
        confirmButton = { TextButton(onClick = { dismiss(); openBackup() }) { Text("Open backup", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold) } },
        dismissButton = { TextButton(onClick = dismiss) { Text("Not now", color = YapSheetPalette.SheetMuted) } }
    )
}
