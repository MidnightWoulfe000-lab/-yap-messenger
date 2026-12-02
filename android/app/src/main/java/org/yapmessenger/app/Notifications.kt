package org.yapmessenger.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent

/** The two notification switches. Both are on by default and are kept on this phone only. */
internal object NotificationSettings {
    private const val FILE = "notification-settings"
    private fun prefs(context: Context) = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
    fun messages(context: Context) = prefs(context).getBoolean("messages", true)
    fun joinRequests(context: Context) = prefs(context).getBoolean("join_requests", true)
    /** Whether notifications may show message text (and the sender in groups). Off by default: phones can be seen by others. */
    fun showText(context: Context) = prefs(context).getBoolean("show_text", false)
    fun setShowText(context: Context, on: Boolean) = prefs(context).edit().putBoolean("show_text", on).apply()
    fun setMessages(context: Context, on: Boolean) = prefs(context).edit().putBoolean("messages", on).apply()
    fun setJoinRequests(context: Context, on: Boolean) = prefs(context).edit().putBoolean("join_requests", on).apply()
}

/** When an alert is due: only when a count goes up (never on the first look), while no screen is open, and the switch is on. */
internal fun alertDue(previous: Int, now: Int, foreground: Boolean, enabled: Boolean) = enabled && !foreground && previous >= 0 && now > previous

/** Join requests this phone can still act on: someone else's, not yet approved by this phone, in a group it belongs to. */
internal fun actionableJoinRequests(groups: List<SecureGroup>): Int =
    groups.filter { it.member }.sumOf { g -> g.requests.count { !it.approvedByMe && !it.mine } }

/** A generic alert for a join request waiting for this phone. It never names the group or the person. */
internal object JoinRequestAlert {
    private const val CHANNEL = "group_requests"
    private const val ID = 3
    fun show(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Group join requests", NotificationManager.IMPORTANCE_DEFAULT).apply {
            description = "A generic alert when someone asks to join a group you can let people into"
            lockscreenVisibility = Notification.VISIBILITY_SECRET
        })
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val notification = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle("Join request")
            .setContentText("Open Yap to review it")
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setContentIntent(open).setAutoCancel(true).build()
        runCatching { manager.notify(ID, notification) }
    }
    fun clear(context: Context) { context.getSystemService(NotificationManager::class.java)?.cancel(ID) }
}
