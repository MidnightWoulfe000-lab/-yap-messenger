package org.yapmessenger.app

/**
 * How a message reached (or left) this phone: straight from the other phone, or through other Yap
 * phones. The mesh envelope carries a hop budget, but the app's message model does not expose it yet
 * (proposal: docs/proposals/message-route-display.md), so real messages are [Unknown]. Only the
 * labelled design preview shows direct and relayed examples. Never guess a route for a live message.
 */
internal sealed interface MessageRoute {
    object Direct : MessageRoute
    data class Relayed(val relays: Int) : MessageRoute
    object Unknown : MessageRoute
}

internal fun messageRoute(message: ChatMessage, preview: Boolean): MessageRoute =
    if (preview) (if (message.id % 2L == 0L) MessageRoute.Direct else MessageRoute.Relayed(2)) else MessageRoute.Unknown

internal fun MessageRoute.describe(preview: Boolean): String = when (this) {
    MessageRoute.Direct -> "Direct, no relays"
    is MessageRoute.Relayed -> "Via $relays ${if (relays == 1) "relay" else "relays"}"
    MessageRoute.Unknown -> "Not recorded on this phone yet"
}.let { if (preview && this != MessageRoute.Unknown) "$it · sample" else it }
