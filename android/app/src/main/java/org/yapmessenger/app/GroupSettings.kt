package org.yapmessenger.app

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

/** The objection window choices the SuperAdmin is offered, in minutes (the group allows 1 to 60). */
internal val WindowChoices = listOf(1, 5, 15, 30, 60)

/** What each toolkit setting does, in one plain sentence. */
internal const val IndependentApprovalText = "In bigger groups (5 or more), the person who brought someone in cannot be the only one to approve them."
internal const val GroupRevokingText = "Members can vote to remove someone. With this off, nobody can be removed by a vote, even a lost or taken phone."
internal const val ScrambleText = "Group scramble: a member removed by a vote has this group wiped from their phone when it reaches them. Best effort only. Only a collective can have it, and the members vote on it."
internal const val CollectiveText = "No admins. Newcomers can be turned away with a reason, and members vote on removals and changes."
internal const val WindowText = "How long members have to answer a newcomer once the group is a collective."

/** A time to answer in few words: "5 min", "1 hour". */
internal fun windowLabel(minutes: Int) = when {
    minutes == 60 -> "1 hour"
    minutes % 60 == 0 && minutes > 60 -> "${minutes / 60} hours"
    else -> "$minutes min"
}

/** One line for the Group settings row on the details page, from the real current values. */
internal fun groupSettingsSummary(s: GroupSettings): String =
    if (s.rejectionReview) "Collective · " + if (s.groupRevoking) "removals by vote" else "no removals by vote"
    else "Admins · ${windowLabel(s.minutes)} to answer"

/** The settings as plain words, for people who may only read them. */
internal fun settingLines(s: GroupSettings): List<String> = listOf(
    "Type: " + if (s.rejectionReview) "collective (no admins)" else "normal group (admins)",
    "Removing people by vote: " + if (s.groupRevoking) "on" else "off",
    "Independent approval: " + if (s.independentApproval) "on" else "off",
    "Time to answer a newcomer: ${s.minutes} minute" + if (s.minutes == 1) "" else "s",
) + if (s.rejectionReview) listOf("Group scramble: " + if (s.groupScramble) "on" else "off") else emptyList()

/** What an open vote would change, in words. */
internal fun describeChange(now: GroupSettings, vote: GroupSettings): String {
    val parts = buildList {
        if (vote.rejectionReview != now.rejectionReview) add(if (vote.rejectionReview) "turn rejection review on" else "go back to a normal group with admins")
        if (vote.groupRevoking != now.groupRevoking) add(if (vote.groupRevoking) "turn removing by vote on" else "turn removing by vote off")
        if (vote.groupScramble != now.groupScramble) add(if (vote.groupScramble) "turn group scramble on" else "turn group scramble off")
        if (vote.independentApproval != now.independentApproval) add(if (vote.independentApproval) "turn independent approval on" else "turn independent approval off")
        if (vote.minutes != now.minutes) add("set the time to answer a newcomer to ${vote.minutes} minutes")
    }
    return if (parts.isEmpty()) "No change" else parts.joinToString(", ").replaceFirstChar { it.uppercase() }
}

@Composable
private fun SettingSwitch(label: String, sentence: String, checked: Boolean, onChecked: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(label, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium)
            Text(sentence, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
        }
        Switch(
            checked = checked,
            onCheckedChange = onChecked,
            modifier = Modifier.semantics { contentDescription = label },
            colors = SwitchDefaults.colors(
                checkedThumbColor = Ink,
                checkedTrackColor = Lime,
                uncheckedThumbColor = YapSheetPalette.SheetMuted,
                uncheckedTrackColor = YapSheetPalette.SheetWhite,
                uncheckedBorderColor = YapSheetPalette.SheetHandle
            )
        )
    }
}

/**
 * The content of the Group settings screen. It shows only what this person may use:
 * the SuperAdmin of a normal group gets the toolkit switches; members of a collective get the vote
 * to go back to a normal group and any open votes; everyone else reads the settings in plain words.
 * [change] sends the changed settings (SuperAdmin), [propose] starts a vote, [vote] backs one.
 */
@Composable
internal fun GroupSettingsSection(group: SecureGroup, change: (JSONObject) -> Unit, propose: (JSONObject) -> Unit, vote: (String) -> Unit) {
    if (!group.member) return
    var confirmCollective by remember { mutableStateOf(false) }
    val s = group.settings
    FormCard {
        if (group.canChangeSettings) {
            SettingSwitch("Removing people by vote", GroupRevokingText, s.groupRevoking) { change(JSONObject().put("group_revoking", it)) }
            SettingSwitch("Independent approval", IndependentApprovalText, s.independentApproval) { change(JSONObject().put("independent_approval", it)) }
            Column(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("Time to answer a newcomer", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium)
                Text(WindowText, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodySmall)
                val choices = (WindowChoices + s.minutes).distinct().sorted()
                YapSegmented(
                    options = choices.map { windowLabel(it) to (it == s.minutes) },
                    modifier = Modifier.padding(top = 6.dp)
                ) { i -> if (choices[i] != s.minutes) change(JSONObject().put("minutes", choices[i])) }
            }
            if (group.canTurnOnCollective) {
                SettingSwitch("Collective (rejection review)", CollectiveText, false) { if (it) confirmCollective = true }
            }
        } else {
            settingLines(s).forEach {
                Text(it, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 2.dp))
            }
            if (group.collective && group.canVoteSettings) {
                group.settingsVotes.forEach { v ->
                    Column(Modifier.fillMaxWidth().padding(top = 10.dp)) {
                        Text(describeChange(s, v.settings), color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
                        Text("${v.supporters} of ${v.threshold} votes needed", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium)
                        if (v.canVote && !v.voted) {
                            TextButton({ vote(v.proposal) }, Modifier.heightIn(min = 48.dp)) {
                                Text("Vote yes", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                            }
                        }
                    }
                }
                if (s.rejectionReview && group.settingsVotes.none { it.settings.groupScramble != s.groupScramble }) {
                    Text(ScrambleText, color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 10.dp))
                    TextButton({ propose(JSONObject().put("group_scramble", !s.groupScramble)) }, Modifier.heightIn(min = 48.dp)) {
                        Text(
                            if (s.groupScramble) "Start a vote to turn group scramble off" else "Start a vote to turn group scramble on",
                            color = YapSheetPalette.PillActiveText,
                            fontWeight = FontWeight.SemiBold
                        )
                    }
                }
                if (s.rejectionReview && group.settingsVotes.none { !it.settings.rejectionReview }) {
                    TextButton({ propose(JSONObject().put("rejection_review", false)) }, Modifier.heightIn(min = 48.dp)) {
                        Text("Start a vote to go back to a normal group", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
                    }
                }
            } else if (group.collective) {
                Text("Settings of a collective change by a member vote.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
            } else {
                Text("Only the SuperAdmin can change these.", color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp))
            }
        }
    }
    if (confirmCollective) AlertDialog(
        onDismissRequest = { confirmCollective = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text("Make this a collective?") },
        text = { Text("Every admin role ends, and there is no SuperAdmin. Newcomers go through rejection review, and any later change to these settings needs a vote of the members. You cannot undo this by yourself.") },
        confirmButton = {
            TextButton({ confirmCollective = false; change(JSONObject().put("rejection_review", true)) }) {
                Text("Make collective", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = {
            TextButton({ confirmCollective = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
        }
    )
}
