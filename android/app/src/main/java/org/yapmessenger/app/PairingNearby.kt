package org.yapmessenger.app

/**
 * When nearby messaging is on only for a pairing (the saved setting is off), this decides when to
 * switch the radio back off. It holds no radio and no clock of its own, so it can be tested alone:
 * every call is given the time.
 *
 * The radio goes off at the first of:
 * - the pairing finished, after a short grace so the last frames and any group join request get through;
 * - the pairing failed;
 * - the person left the pairing screens and nothing is in progress;
 * - [limitMs] after it was switched on, as a safety limit.
 */
internal class PairingNearby(
    private val limitMs: Long = LIMIT_MS,
    private val graceMs: Long = GRACE_MS,
    private val leaveMs: Long = LEAVE_MS
) {
    private var on = false
    private var startedAt = 0L
    private var endsAt = -1L
    private var closedSince = -1L

    @get:Synchronized
    val active: Boolean get() = on

    /**
     * A pairing starts. Returns true when the radio must be started for it: false when nearby messaging
     * is already on for good, or when an earlier pairing already has it on (its timers start again).
     */
    @Synchronized
    fun begin(now: Long, savedOn: Boolean): Boolean {
        if (savedOn) return false
        val start = !on
        on = true; startedAt = now; endsAt = -1L; closedSince = -1L
        return start
    }

    /** The pairing finished (or the group join was sent or refused): stop after a short grace. */
    @Synchronized
    fun finished(now: Long) { if (on && endsAt < 0) endsAt = now + graceMs }

    /** The pairing failed or expired: stop now. */
    @Synchronized
    fun failed(now: Long) { if (on) endsAt = if (endsAt < 0) now else minOf(endsAt, now) }

    /** The person turned nearby messaging on themselves: it is the normal saved "on" now, never switched off here. */
    @Synchronized
    fun userTurnedOn(): Boolean { val was = on; on = false; return was }

    /** The session is over. Returns true if it was on, so the caller stops the radio exactly once. */
    @Synchronized
    fun end(): Boolean { val was = on; on = false; return was }

    /** True when the radio should be switched off now. [screenOpen]: a pairing screen is showing. [inProgress]: a pairing is still running. */
    @Synchronized
    fun shouldStop(now: Long, screenOpen: Boolean, inProgress: Boolean): Boolean {
        if (!on) return false
        if (now - startedAt >= limitMs) return true
        if (endsAt >= 0 && now >= endsAt) return true
        if (screenOpen || inProgress) closedSince = -1L
        else {
            if (closedSince < 0) closedSince = now
            // Moving between two pairing screens closes one and opens the next in the same moment.
            if (now - closedSince >= leaveMs) return true
        }
        return false
    }

    companion object {
        const val LIMIT_MS = 3 * 60_000L
        const val GRACE_MS = 5_000L
        const val LEAVE_MS = 1_500L
    }
}
