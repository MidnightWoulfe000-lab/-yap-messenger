package org.yapmessenger.app

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink

/**
 * Chat order: by the time the sender wrote each message (the time inside the sealed envelope), so
 * a message that came by a slower route does not show after a newer one. Messages with the same
 * time keep the order they arrived in (the sort is stable).
 */
internal fun <T> inSentOrder(items: List<T>, sentAt: (T) -> Long): List<T> = items.sortedBy(sentAt)

/** [selected] with [id] added or removed. */
internal fun toggled(selected: List<String>, id: String): List<String> = if (id in selected) selected - id else selected + id

/** The pinned list after pinning or unpinning [ids], or null when more than [limit] would be pinned. */
internal fun pinChange(pinned: List<String>, ids: Collection<String>, on: Boolean, limit: Int): List<String>? {
    if (!on) return pinned.filter { it !in ids }
    val next = pinned + ids.filter { it !in pinned }
    return next.takeIf { it.size <= limit }
}

/** What the Pin button does for this selection: unpin only when every chosen chat is already pinned. */
internal fun selectionAllPinned(pinned: List<String>, selected: List<String>) = selected.isNotEmpty() && selected.all { it in pinned }

/** Chats shown on the main list: archived ones left out, pinned ones first in the order they were pinned. */
internal fun mainList(chats: List<ChatSummary>, archived: Set<String>, pinned: List<String>): List<ChatSummary> {
    val shown = chats.filter { it.id !in archived }
    val top = pinned.mapNotNull { id -> shown.firstOrNull { it.id == id } }
    return top + shown.filter { it !in top }
}

internal fun archivedList(chats: List<ChatSummary>, archived: Set<String>): List<ChatSummary> = chats.filter { it.id in archived }

/** Waiting requests are not chats yet: they cannot be selected, archived or cleared. */
internal fun selectable(chat: ChatSummary) = !chat.waiting

/** The line under a chat's name: an unsent draft wins over the last message. */
internal fun listSnippet(snippet: String, draft: String): Pair<String?, String> {
    val text = draft.trim().replace('\n', ' ')
    return if (text.isEmpty()) null to snippet else "Draft: " to text
}

// ------------------------------------------------------------------ inside a chat

/** Whether a message is plain text a person typed: only these are searched. */
internal fun isTextMessage(m: ChatMessage) = !m.notice && m.attachment == null && m.fileName == null && m.body.isNotBlank()

/** Positions (in [messages]) of the text messages containing [query], oldest first. */
internal fun searchMatches(messages: List<ChatMessage>, query: String): List<Int> {
    val q = query.trim()
    if (q.isEmpty()) return emptyList()
    return messages.indices.filter { isTextMessage(messages[it]) && messages[it].body.contains(q, ignoreCase = true) }
}

/** The next match when moving up (towards older) or down; wraps round. [current] is an index into [matches]. */
internal fun stepMatch(current: Int, count: Int, up: Boolean): Int =
    if (count == 0) 0 else if (up) (current - 1 + count) % count else (current + 1) % count

/** Copy for several selected messages: their texts, oldest first, one per line. Photos and files without a caption add nothing. */
internal fun selectionCopyText(messages: List<ChatMessage>, ids: Set<Long>): String =
    messages.filter { it.id in ids }.mapNotNull { messageCopyText(it) }.joinToString("\n")

/** Messages that arrived from someone else after the first [seen] were already on screen. */
internal fun newSince(messages: List<ChatMessage>, seen: Int): Int =
    messages.drop(seen.coerceAtLeast(0)).count { !it.mine && !it.notice }

// ------------------------------------------------------------------ links

internal enum class LinkKind { Web, Email, Phone }
internal data class LinkSpan(val start: Int, val end: Int, val kind: LinkKind, val target: String)

private val webPattern = Regex("""(?i)\b(?:https?://|www\.)[^\s<>"]+""")
private val emailPattern = Regex("""[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}""")
private val phonePattern = Regex("""(?<![\w+@.])\+?\d[\d ()\-]{5,}\d(?![\w@])""")

/** Web addresses, email addresses and phone numbers in [text], without overlaps. Only http and https links are made. */
internal fun findLinks(text: String): List<LinkSpan> {
    val found = ArrayList<LinkSpan>()
    for (m in webPattern.findAll(text)) {
        var end = m.range.last + 1
        while (end > m.range.first && text[end - 1] in ".,;:!?)]}'\"") end--
        val raw = text.substring(m.range.first, end)
        if (raw.length > 4) found += LinkSpan(m.range.first, end, LinkKind.Web, if (raw.startsWith("www.", true)) "https://$raw" else raw)
    }
    for (m in emailPattern.findAll(text)) found += LinkSpan(m.range.first, m.range.last + 1, LinkKind.Email, "mailto:${m.value}")
    for (m in phonePattern.findAll(text)) {
        val digits = m.value.count { it.isDigit() }
        if (digits in 7..15) found += LinkSpan(m.range.first, m.range.last + 1, LinkKind.Phone, "tel:" + m.value.filter { it.isDigit() || it == '+' })
    }
    val out = ArrayList<LinkSpan>()
    for (l in found.sortedWith(compareBy({ it.start }, { -(it.end - it.start) }))) if (out.isEmpty() || l.start >= out.last().end) out += l
    return out
}

/**
 * Message text with tappable links and, while searching, the matches marked. [active] marks the match
 * the up and down buttons are on.
 */
internal fun messageText(body: String, linkColour: Color, query: String = "", active: Boolean = false, marker: Color = Color.Unspecified, activeMarker: Color = Color.Unspecified): AnnotatedString {
    val links = findLinks(body)
    return buildAnnotatedString {
        var at = 0
        for (l in links) {
            if (l.start > at) append(body.substring(at, l.start))
            withLink(LinkAnnotation.Url(l.target, TextLinkStyles(SpanStyle(color = linkColour, textDecoration = TextDecoration.Underline, fontWeight = FontWeight.SemiBold)))) { append(body.substring(l.start, l.end)) }
            at = l.end
        }
        if (at < body.length) append(body.substring(at))
        val q = query.trim()
        if (q.isNotEmpty()) {
            var from = 0
            while (true) {
                val i = body.indexOf(q, from, ignoreCase = true)
                if (i < 0) break
                addStyle(SpanStyle(background = if (active) activeMarker else marker), i, i + q.length)
                from = i + q.length
            }
        }
    }
}
