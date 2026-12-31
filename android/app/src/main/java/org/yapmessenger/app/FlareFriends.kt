package org.yapmessenger.app

import org.json.JSONArray
import org.json.JSONObject

/*
 * Flare for friends over the internet route (flare engine specification 5.3). The endpoint does the sending, holding, expiry and
 * deleting; this file holds the host's rules around it: what the switches ask of the endpoint, which flares fit, and how the endpoint's
 * list of held flares becomes the posts the Flare tab shows. Nothing here touches the nearby messaging code.
 */

/** What the endpoint is told when a Flare switch changes (the table in section 1.9, friends column). */
internal data class FlarePolicyCall(
    val allowed: Boolean,
    val cancelSends: Boolean = false,
    val deleteHeld: Boolean = false,
    val hideHeld: Boolean = false,
    val showAgain: Boolean = false
) {
    fun toJson(): JSONObject = JSONObject().put("allowed", allowed).put("cancel_sends", cancelSends)
        .put("delete_held", deleteHeld).put("hide_held", hideHeld).put("show_again", showAgain)
}

internal object FlareFriendsPolicy {
    /** Friends flares are allowed while the person's Flare choice is on and Enhanced security is off. Nearby messaging and the internet setting do not change this. */
    fun allowed(wanted: Boolean, enhanced: Boolean) = wanted && !enhanced

    /** "Hide me now": pending sends cancelled and held friends flares, own ones too, deleted (section 1.9). */
    val hideMeNow = FlarePolicyCall(false, cancelSends = true, deleteHeld = true)

    /**
     * The call to make when the answer may have changed, or null when nothing changed. [previous] is null at app start: the endpoint is told
     * where things stand, and flares hidden by an earlier switch-off are shown if Flare is on. Switching off hides what is held (it comes back if
     * Flare is switched on before it expires); Enhanced security deletes it. Cancelled sends are never restarted.
     * Enhanced security deletes even when Flare was already switched off ([previousEnhanced] says whether it was on at the last call), because
     * flares hidden by that switch-off are still stored.
     */
    fun next(previous: Boolean?, wanted: Boolean, enhanced: Boolean, previousEnhanced: Boolean = false): FlarePolicyCall? {
        val now = allowed(wanted, enhanced)
        return when {
            enhanced && (previous == null || !previousEnhanced) -> hideMeNow
            previous == null -> FlarePolicyCall(now, showAgain = now)
            previous == now -> null
            now -> FlarePolicyCall(true, showAgain = true)
            else -> FlarePolicyCall(false, cancelSends = true, hideHeld = true)
        }
    }
}

internal object FlareFriendsLimits {
    const val PHOTO_MAX = 102_400
    const val CLIP_MAX = 256_000
    const val PHOTO_MIME = "image/webp"
    const val CLIP_MIME = "video/mp4"

    /** The MIME type to send a draft as, or null when it is too big for friends (it can still go to people nearby). */
    fun mimeFor(kind: FlareKind, size: Int): String? = when {
        size <= 0 -> null
        kind == FlareKind.Photo && size <= PHOTO_MAX -> PHOTO_MIME
        kind == FlareKind.Clip && size <= CLIP_MAX -> CLIP_MIME
        else -> null
    }

    /** As above, but labels a photo from its own bytes: it is JPEG where the phone's WebP encoder was poor. */
    fun mimeFor(kind: FlareKind, data: ByteArray): String? =
        mimeFor(kind, data.size)?.let { if (kind == FlareKind.Photo && FlareImage.startsAsJpeg(data)) "image/jpeg" else it }
}

/** Who a friends flare goes to: null is every friend, a list is exactly those contact ids (`SecureContact.id`). */
internal object FlareFriendsRecipients {
    /** The reason to refuse before asking the endpoint, or null. An empty list must never become "every friend". */
    fun refusal(to: List<String>?): String? = if (to != null && to.isEmpty()) "Choose at least one friend." else null

    /** Adds `to` to the `flare_post` arguments, leaving the key out for every friend. */
    fun put(args: JSONObject, to: List<String>?): JSONObject = if (to == null) args else args.put("to", JSONArray(to))
}

/** One held flare as the endpoint lists it. */
internal data class HeldFlare(val id: String, val own: Boolean, val kind: FlareKind, val mime: String, val contact: String, val posted: Long)

internal object FlareFriendsView {
    /** The held flares in a view that can be shown now (complete and not hidden), newest first. Own copies are listed too; the feed shows only the others. */
    fun held(view: JSONObject?): List<HeldFlare> {
        val items = view?.optJSONObject("flares")?.optJSONArray("items") ?: return emptyList()
        return (0 until items.length()).mapNotNull { i ->
            val o = items.optJSONObject(i) ?: return@mapNotNull null
            val id = o.optString("id").takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            if (o.optBoolean("hidden") || !o.optBoolean("ready")) return@mapNotNull null
            HeldFlare(id, o.optBoolean("own"), if (o.optInt("kind") == 3) FlareKind.Clip else FlareKind.Photo, o.optString("mime"), o.optString("contact"), o.optLong("posted"))
        }
    }

    /** The IDs the endpoint named in the lists of one call result. */
    fun ids(data: JSONObject?, name: String): List<String> {
        val list = data?.optJSONArray(name) ?: return emptyList()
        return (0 until list.length()).mapNotNull { list.optString(it).takeIf { s -> s.isNotEmpty() } }
    }
}
