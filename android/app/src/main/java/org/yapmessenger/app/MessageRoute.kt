package org.yapmessenger.app

/**
 * How a message reached this phone, from the hop count its envelope reports (owner decision, 1 December
 * 2026, docs/proposals/message-route-display.md). Only how many phones passed it on is shown, never who.
 * The hop byte sits outside the envelope's binding, so a carrier could change it: it is labelled as
 * reported, not proven. A message you sent has no route: the sender cannot know it.
 */
internal sealed interface MessageRoute {
    object Direct : MessageRoute
    data class Relayed(val relays: Int) : MessageRoute
    /** A received message from before the hop count was kept. */
    object Unknown : MessageRoute
    /** A message this phone sent. */
    object NotKnownWhenSent : MessageRoute
}

/** The hops every envelope starts with (`MAX_HOPS` in core/src/envelope.rs). */
internal const val START_HOPS = 8

internal fun routeFromHops(hopsLeft: Int): MessageRoute {
    val passed = (START_HOPS - hopsLeft).coerceIn(0, START_HOPS)
    return if (passed == 0) MessageRoute.Direct else MessageRoute.Relayed(passed)
}

internal fun messageRoute(message: ChatMessage, preview: Boolean): MessageRoute = when {
    preview -> if (message.id % 2L == 0L) MessageRoute.Direct else MessageRoute.Relayed(2)
    message.mine -> MessageRoute.NotKnownWhenSent
    message.hopsLeft != null -> routeFromHops(message.hopsLeft)
    else -> MessageRoute.Unknown
}

internal fun MessageRoute.describe(preview: Boolean): String = when (this) {
    MessageRoute.Direct -> if (preview) "Direct" else "Direct · as the envelope reports, not proven"
    is MessageRoute.Relayed -> "Passed on by $relays ${if (relays == 1) "phone" else "phones"}" + if (preview) "" else " · as the envelope reports, not proven"
    MessageRoute.Unknown -> "Not recorded for this message"
    MessageRoute.NotKnownWhenSent -> "Route not known for messages you send"
}.let { if (preview && this != MessageRoute.Unknown && this != MessageRoute.NotKnownWhenSent) "$it · sample" else it }

/**
 * One plain line about how a message travelled, from the routes the endpoint recorded, or null when
 * none is known (older messages). Nothing here names a device or relay.
 */
internal fun travelLine(mine: Boolean, via: List<String>): String? {
    val routes = listOf("nearby", "internet", "direct").filter { it in via }
    if (routes.isEmpty()) return null
    if (!mine) return when (routes.first()) {
        "nearby" -> "Came nearby"
        "internet" -> "Came over the internet (through Tor)"
        else -> "Came direct, phone to phone"
    }
    val parts = routes.map { when (it) { "nearby" -> "nearby"; "internet" -> "over the internet"; else -> "direct, phone to phone" } }
    return "Sent " + if (parts.size == 1) parts[0] else parts.dropLast(1).joinToString(", ") + " and " + parts.last()
}
