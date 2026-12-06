package org.yapmessenger.app

import android.content.Context
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * How a sleeping phone is told that something is waiting for it (docs/proposals/internet-v2-stage2.md, section 2).
 *
 * Each way of doing it sits behind this one small interface so another can be added later (for
 * example Google push in a Play Store build) without touching the rest. A wake-up carries nothing:
 * it only makes Yap collect at once.
 */
internal interface WakeUps {
    /** The value saved in settings. */
    val id: String
    /** The words shown in Settings. */
    val label: String
    /** True when this way can work on this phone now. */
    fun available(context: Context): Boolean
    /** Starts: for UnifiedPush, registers with the distributor so an address arrives. */
    fun start(context: Context)
    /** Stops: friends are told to stop (an empty address) by the caller. */
    fun stop(context: Context)

    companion object {
        val all: List<WakeUps> = listOf(JustYap, UnifiedPushWakeUps, BuiltInWakeUps)
        fun of(id: String?): WakeUps = all.firstOrNull { it.id == id } ?: JustYap
        /** UnifiedPush when a distributor is installed, otherwise Built-in (no extra app). */
        fun default(context: Context): WakeUps = defaultFor(UnifiedPushWakeUps.available(context))
        fun defaultFor(distributorInstalled: Boolean): WakeUps = if (distributorInstalled) UnifiedPushWakeUps else BuiltInWakeUps
    }
}

/** What the Network screen shows and changes for stage 2: the Wake-ups choice and Direct. */
internal class InternetOptions(
    val wakeUps: String,
    val unifiedPushAvailable: Boolean,
    val direct: Boolean,
    val setWakeUps: (String) -> Unit,
    val setDirect: (Boolean) -> Unit,
    val directStatus: DirectStatus = DirectStatus(DirectPhase.Off),
    /** Friends handed an envelope directly in the last hour. */
    val reachedLastHour: Int = 0,
    /** Built-in only: listen through Tor (true) or connect directly (false), and make a new topic. */
    val builtInViaTor: Boolean = false,
    val setBuiltInViaTor: (Boolean) -> Unit = {},
    val newBuiltInAddress: () -> Unit = {},
) {
    companion object {
        val None = InternetOptions(JustYap.id, false, true, {}, {})
    }
}

/** Yap checks for itself: every 30 seconds while open, every 15 minutes in the background with the mesh service. */
internal object JustYap : WakeUps {
    override val id = "just_yap"
    override val label = "Just Yap"
    override fun available(context: Context) = true
    override fun start(context: Context) {}
    override fun stop(context: Context) {}
}

/** A distributor app such as ntfy keeps one connection open for all apps and wakes Yap. */
internal object UnifiedPushWakeUps : WakeUps {
    override val id = "unified_push"
    override val label = "UnifiedPush"
    /** Where to read about distributors. */
    const val DISTRIBUTOR_HELP = "https://ntfy.sh"
    override fun available(context: Context) = distributors(context).isNotEmpty()
    private fun distributors(context: Context): List<String> =
        runCatching { UnifiedPush.getDistributors(context).filter { it != context.packageName } }.getOrDefault(emptyList())

    override fun start(context: Context) {
        val app = context.applicationContext
        runCatching {
            if (UnifiedPush.getAckDistributor(app) == null) {
                val choice = distributors(app).firstOrNull() ?: return
                UnifiedPush.saveDistributor(app, choice)
            }
            UnifiedPush.register(app, messageForDistributor = "Yap wake-ups")
        }.onFailure { MeshLog.i("wake-ups: could not register (${it.javaClass.simpleName})") }
    }

    override fun stop(context: Context) {
        runCatching { UnifiedPush.unregister(context.applicationContext) }
    }
}

/**
 * Receives the distributor's events. A message has no content that matters: it means "collect now".
 * The address is never logged.
 */
class YapPushService : PushService() {
    private val model get() = SecureModel.get(application)

    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        model.pushEndpointChanged(endpoint.url)
    }

    override fun onMessage(message: PushMessage, instance: String) {
        WakeHold.hold(this)
        model.wakeUp()
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        MeshLog.i("wake-ups: the distributor refused the registration")
        model.pushEndpointChanged("")
    }

    override fun onUnregistered(instance: String) {
        model.pushEndpointChanged("")
    }
}
