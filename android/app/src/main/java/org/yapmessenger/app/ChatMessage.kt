package org.yapmessenger.app

/** IDs and timestamps are local UI observations, not protocol IDs or delivery receipts. */
internal data class ChatMessage(
    val mine: Boolean,
    val body: String,
    val state: String = "",
    val id: Long = 0,
    val createdAt: Long = 0,
    val acknowledgedAt: Long? = null,
    val failureReason: String? = null,
    // Populated only by the explicitly labelled design-preview fixtures.
    val fileName: String? = null,
    val fileSize: String? = null,
    val recipientReceiptAt: Long? = null,
    val secure: Boolean = false,
    val attachment: AttachmentRef? = null,
    /** A message in a group: its own real state only. Groups have no delivery receipts. */
    val group: Boolean = false,
    /** A line the app writes into the chat (such as "Sam changed the group name"), not a message anyone sent. */
    val notice: Boolean = false,
    /** In a group, the name of the member who sent a received message (from the group's own records). */
    val sender: String? = null,
    /** Hops left in the envelope when it arrived (received messages only; reported by the envelope, not proven). */
    val hopsLeft: Int? = null,
    /** How it is known to have travelled: "nearby", "internet" (received: one route; sent: each that confirmed it). */
    val via: List<String> = emptyList(),
    /** In a group, the message's id in the endpoint (needed to delete it on this phone). */
    val gid: String? = null,
    /** The message's id in the endpoint, the same on every phone. Replies and reactions name a message by it. */
    val msgId: String? = null,
    /** The id of the message this one answers and the sender's copy of what it said (up to 100 characters). */
    val replyTo: String? = null,
    val replyQuote: String? = null,
    /** The sender marked it "Forwarded". */
    val forwarded: Boolean = false,
    /** One reaction per person. */
    val reactions: List<ReactionRef> = emptyList()
)

/** One person's reaction: [who] is "me" for this phone's owner, otherwise the other person (a member key in a group). */
internal data class ReactionRef(val who: String, val emoji: String)

/** What the next message answers, shown above the composer. */
internal data class ReplyTarget(val msgId: String, val quote: String, val author: String)

/** The six reactions the long-press row offers. The format accepts any, so a later version can offer more. */
internal val QuickReactions = listOf("\uD83D\uDC4D", "\u2764\uFE0F", "\uD83D\uDE02", "\uD83D\uDE2E", "\uD83D\uDE22", "\uD83D\uDE4F")

/** A copy of [text] short enough and clean enough to be sent as a quote: one line, 100 characters at most. */
internal fun quoteOf(text: String): String {
    val flat = text.map { if (it.isISOControl() || it == '\n') ' ' else it }.joinToString("").trim().replace(Regex(" {2,}"), " ")
    val points = flat.codePoints().toArray()
    return if (points.size <= 100) flat else String(points, 0, 99) + "\u2026"
}

/** The reactions a message JSON carries (empty when it has none). */
internal fun parseReactions(items: org.json.JSONArray?): List<ReactionRef> =
    if (items == null) emptyList() else (0 until items.length()).mapNotNull { i -> items.optJSONObject(i)?.let { ReactionRef(it.optString("who"), it.optString("emoji")) } }

/** The routes a message JSON carries (empty when not known). */
internal fun parseVia(items: org.json.JSONArray?): List<String> =
    if (items == null) emptyList() else (0 until items.length()).map { items.optString(it) }.filter { it == "nearby" || it == "internet" || it == "direct" }

/** Reactions grouped by emoji, most used first: the chips under a bubble. The flag says one of them is mine. */
internal fun reactionChips(reactions: List<ReactionRef>): List<Triple<String, Int, Boolean>> =
    reactions.groupBy { it.emoji }.map { (e, l) -> Triple(e, l.size, l.any { it.who == "me" }) }.sortedByDescending { it.second }

/** An attachment as the endpoint reports it. [state] is 0 when it is not in the store, 1 receiving, 3 ready. */
internal data class AttachmentRef(
    val id: String, val kind: Int, val name: String, val mime: String, val size: Long,
    val state: Int = 0, val received: Long = 0, val encryptedSize: Long = 0,
    /** The length of a voice note in milliseconds (zero for anything else). */
    val voiceMs: Long = 0,
    /** An incoming attachment that was not kept because the storage limit was reached. */
    val noSpace: Boolean = false
) {
    val ready get() = state == 3
}

/** The file name that marks a profile photo sent automatically after pairing. */
internal const val AvatarFileName = "yap-avatar"

/**
 * A text field of the endpoint's JSON, or null when it is missing, null or empty. (org.json's own optString turns a JSON null into the
 * text "null", which once made every plain message look like a reply.)
 */
internal fun optText(o: org.json.JSONObject, key: String): String? = if (o.isNull(key)) null else o.optString(key).ifEmpty { null }

/**
 * Whether [text] is exactly one emoji: a symbol or pictograph, a flag (two regional indicators) or a keycap, then any variation
 * selectors, skin tones and tag characters, optionally joined to more of the same by zero-width joiners. The same rule as the endpoint's,
 * so a reaction this phone offers is one the other phone accepts. Two emoji, text, or more than 16 code points or 64 bytes is not.
 */
internal fun isSingleEmoji(text: String): Boolean {
    val points = text.codePoints().toArray()
    if (points.isEmpty() || points.size > 16 || text.toByteArray(Charsets.UTF_8).size > 64) return false
    fun modifier(c: Int) = c == 0xFE0E || c == 0xFE0F || c == 0x20E3 || c in 0x1F3FB..0x1F3FF || c in 0xE0020..0xE007F
    fun regional(c: Int) = c in 0x1F1E6..0x1F1FF
    fun base(c: Int) = !Character.isISOControl(c) && !Character.isWhitespace(c) && !modifier(c) && c != 0x200D &&
        (c == 0xA9 || c == 0xAE || c == 0x203C || c == 0x2049 || c == 0x2122 || c == 0x2139 || c == 0x24C2 || c in 0x2190..0x2BFF ||
            c == 0x3030 || c == 0x303D || c == 0x3297 || c == 0x3299 || c in 0x1F000..0x1FAFF)
    var i = 0
    var parts = 0
    while (true) {
        val first = points.getOrNull(i++) ?: return false
        if ((first in '0'.code..'9'.code) || first == '#'.code || first == '*'.code) {
            if (points.getOrNull(i) == 0xFE0F) i++
            if (points.getOrNull(i++) != 0x20E3) return false
        } else if (regional(first)) {
            if (!regional(points.getOrNull(i++) ?: return false)) return false
        } else if (!base(first)) return false
        while (i < points.size && modifier(points[i])) i++
        parts++
        if (i == points.size) return true
        if (points[i++] != 0x200D || parts >= 8) return false
    }
}
