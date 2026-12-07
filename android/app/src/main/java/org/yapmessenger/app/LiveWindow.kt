package org.yapmessenger.app

/** What a [LiveWindow] update changed. */
internal enum class LiveChange { None, Opened, Closed }

/**
 * When the internet transport keeps live relay subscriptions open (docs/proposals/internet-v2-stage2.md,
 * "Live subscriptions"). The window is open while Yap is in the foreground, and for [lingerMs] after the
 * last of: a wake-up, Yap going to the background, a message being sent, an envelope arriving. Then it
 * closes, to save battery. Times are elapsed milliseconds. Pure logic with no threads of its own, so the
 * rules can be tested; the methods are synchronized because the messaging worker and the poll thread
 * both use it.
 */
internal class LiveWindow(private val lingerMs: Long = 120_000L) {
    private var lastActivity = -1L
    private var wasForeground = false
    private var open = false

    val isOpen: Boolean @Synchronized get() = open

    @Synchronized fun noteWake(now: Long) { lastActivity = now }
    @Synchronized fun noteSend(now: Long) { lastActivity = now }
    @Synchronized fun noteEnvelope(now: Long) { lastActivity = now }

    /**
     * Brings the window up to date. [allowOpen] is false for callers that only keep an open window
     * going or close it (they run where no endpoint call may be made), so a window is only ever
     * opened by a caller that can then start the subscriptions.
     */
    @Synchronized fun update(now: Long, foreground: Boolean, allowOpen: Boolean = true): LiveChange {
        if (foreground) lastActivity = now
        else if (wasForeground) lastActivity = now // went to the background just now
        wasForeground = foreground
        val wanted = foreground || (lastActivity >= 0 && now - lastActivity < lingerMs)
        return when {
            wanted && !open && allowOpen -> { open = true; LiveChange.Opened }
            !wanted && open -> { open = false; LiveChange.Closed }
            else -> LiveChange.None
        }
    }

    /** Closes the window at once (the internet setting was turned off). */
    @Synchronized fun close(): Boolean { val was = open; open = false; lastActivity = -1; return was }
}
