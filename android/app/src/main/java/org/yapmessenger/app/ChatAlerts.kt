package org.yapmessenger.app

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Chats that just got a new incoming message and should raise an alert. [previous] is null on the first look
 * (nothing is announced for what was already there). Muted chats are skipped, but the caller still records
 * their counts, so unmuting never replays old messages.
 */
internal fun chatsToAlert(previous: Map<String, Int>?, now: Map<String, Int>, foreground: Boolean, enabled: Boolean, muted: (String) -> Boolean): List<String> =
    if (previous == null || foreground || !enabled) emptyList()
    else now.filter { (id, count) -> count > (previous[id] ?: 0) && !muted(id) }.keys.sorted()

/** The notification body. Without "show message text" it never reveals the content or the sender. */
internal fun alertBody(count: Int, showText: Boolean, text: String?, sender: String?): String = when {
    !showText || text.isNullOrBlank() -> if (count > 1) "$count new messages" else "New message"
    sender != null -> "$sender: $text"
    else -> text
}

/**
 * Reactions other people left on this phone's own messages, one entry per person and message: "chat|message|who|emoji".
 * A reaction on someone else's message, or this phone's own, never makes an alert.
 */
internal fun reactionKeys(chat: String, messages: List<ChatMessage>): Set<String> =
    messages.filter { it.mine && it.msgId != null }.flatMap { m -> m.reactions.filter { it.who != "me" }.map { "$chat|${m.msgId}|${it.who}|${it.emoji}" } }.toSet()

/** Chats with a reaction that was not there before. Nothing on the first look, in the foreground, when switched off, or in a muted chat. */
internal fun chatsWithNewReactions(previous: Set<String>?, now: Set<String>, foreground: Boolean, enabled: Boolean, muted: (String) -> Boolean): List<String> =
    if (previous == null || foreground || !enabled) emptyList()
    else (now - previous).map { it.substringBefore('|') }.distinct().filter { !muted(it) }.sorted()

/** What an attachment is called when it is the last message: its kind, never its file name. */
internal fun attachmentLabel(kind: Int, mime: String = "", name: String = "") = when {
    kind == 3 && mime.equals("image/gif", ignoreCase = true) -> "GIF"
    kind == 3 && AttachmentRef("", kind, name, mime, 0).isSticker -> "Sticker"
    else -> when (kind) { 1 -> "Photo"; 2 -> "Voice note"; else -> "File" }
}

/** Asks the app to open one chat. Set by a tapped notification and used once the app is unlocked and showing. */
internal object ChatOpenRequest {
    var chat by mutableStateOf<String?>(null)
}

/** One notification per chat, grouped under one summary. Chat ids are the ones the chat list uses ("secure:…" or "group:…"). */
internal object ChatAlerts {
    private const val CHANNEL = "chat_messages"
    private const val GROUP = "yap_messages"
    private const val SUMMARY_ID = 4
    const val EXTRA_CHAT = "org.yapmessenger.app.CHAT"
    const val REPLY_KEY = "reply"
    private var last: Map<String, Int>? = null
    private var lastReactions: Set<String>? = null

    private fun notificationId(chat: String) = 1000 + (chat.hashCode() and 0x3fffffff)

    /** Called with each new snapshot (the protected model only passes it through). */
    fun update(context: Context, snapshot: SecureSnapshot, foreground: Boolean) {
        val now = HashMap<String, Int>()
        snapshot.contacts.forEach { now["secure:${it.id}"] = it.unread }
        snapshot.groupUnread.forEach { (group, count) -> now["group:$group"] = count }
        val previous = last
        last = now
        // A chat read elsewhere no longer needs its notification.
        previous?.forEach { (id, count) -> if (count > 0 && (now[id] ?: 0) == 0) clear(context, id) }
        val prefs = ChatPrefs.on(context)
        val due = chatsToAlert(previous, now, foreground, NotificationSettings.messages(context)) { prefs.isMuted(it) }
        due.forEach { show(context, snapshot, it, now.getValue(it)) }
        val reactions = HashSet<String>()
        snapshot.contacts.forEach { c -> reactions += reactionKeys("secure:${c.id}", snapshot.history.filter { it.contact == c.id }.map { it.message }) }
        snapshot.groupChats.forEach { (g, list) -> reactions += reactionKeys("group:$g", list) }
        val before = lastReactions
        lastReactions = reactions
        chatsWithNewReactions(before, reactions, foreground, NotificationSettings.messages(context)) { prefs.isMuted(it) }
            .forEach { showReaction(context, snapshot, it, reactions.filter { k -> k.substringBefore('|') == it && k !in before.orEmpty() }) }
    }

    /** One quiet alert per chat for reactions to the person's own messages. The emoji is shown only if message text is shown. */
    private fun showReaction(context: Context, snapshot: SecureSnapshot, chat: String, fresh: List<String>) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        channel(manager)
        val text = if (NotificationSettings.showText(context)) "Reacted ${fresh.joinToString(" ") { it.substringAfterLast('|') }} to your message" else "New reaction"
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle(title(snapshot, chat)).setContentText(text)
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setGroup(GROUP).setContentIntent(openChat(context, chat)).setAutoCancel(true)
        runCatching { manager.notify(notificationId(chat) + 1, builder.build()) }
    }

    private fun lastIncoming(snapshot: SecureSnapshot, chat: String): Pair<String?, String?> {
        val message = if (chat.startsWith("secure:")) {
            val id = chat.removePrefix("secure:")
            snapshot.history.lastOrNull { it.contact == id && !it.message.mine }?.message
        } else snapshot.groupChats[chat.removePrefix("group:")]?.lastOrNull { !it.mine }
        message ?: return null to null
        val text = message.attachment?.let { attachmentLabel(it.kind, it.mime, it.name) } ?: message.body
        return text to message.sender
    }

    private fun title(snapshot: SecureSnapshot, chat: String): String =
        if (chat.startsWith("secure:")) snapshot.contacts.firstOrNull { it.id == chat.removePrefix("secure:") }?.name?.takeIf { it.isNotBlank() } ?: "Yap"
        else snapshot.groups.firstOrNull { it.id == chat.removePrefix("group:") }?.let(::groupName) ?: "Group"

    private fun openChat(context: Context, chat: String) = PendingIntent.getActivity(context, notificationId(chat),
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(EXTRA_CHAT, chat),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

    private fun channel(manager: NotificationManager) = manager.createNotificationChannel(
        NotificationChannel(CHANNEL, "New messages", NotificationManager.IMPORTANCE_DEFAULT).apply {
            description = "One alert per chat. Message text is shown only if you turn that on in Settings"
            lockscreenVisibility = Notification.VISIBILITY_SECRET
        })

    private fun show(context: Context, snapshot: SecureSnapshot, chat: String, count: Int) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        channel(manager)
        val showText = NotificationSettings.showText(context)
        val (text, sender) = if (showText) lastIncoming(snapshot, chat) else null to null
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle(title(snapshot, chat))
            .setContentText(alertBody(count, showText, text, sender))
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setGroup(GROUP).setContentIntent(openChat(context, chat)).setAutoCancel(true)
        // Reply only when text is shown: the person can then see what they are answering.
        if (showText && text != null) builder.addAction(replyAction(context, chat))
        val summary = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle("Yap").setContentText("New messages")
            .setVisibility(Notification.VISIBILITY_SECRET)
            .setGroup(GROUP).setGroupSummary(true).setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build()
        runCatching { manager.notify(notificationId(chat), builder.build()); manager.notify(SUMMARY_ID, summary) } // denied permission: skip quietly
    }

    private fun replyAction(context: Context, chat: String): Notification.Action {
        val intent = Intent(context, ReplyReceiver::class.java).putExtra(EXTRA_CHAT, chat)
        // Android fills in the typed text, so this has to be mutable. It is an explicit intent and the receiver is not exported.
        val pending = PendingIntent.getBroadcast(context, notificationId(chat), intent, PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        return Notification.Action.Builder(Icon.createWithResource(context, R.drawable.ic_yap_foreground), "Reply", pending)
            .addRemoteInput(RemoteInput.Builder(REPLY_KEY).setLabel("Reply").build()).build()
    }

    /** Removes one chat's notification, and the summary when no chat notification is left. */
    fun clear(context: Context, chat: String) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.cancel(notificationId(chat))
        val remaining = runCatching { manager.activeNotifications.count { it.id != SUMMARY_ID && it.notification.group == GROUP } }.getOrDefault(0)
        if (remaining == 0) manager.cancel(SUMMARY_ID)
    }

    /** A reply that could not be sent says so. Nothing is claimed as sent. */
    fun replyFailed(context: Context, chat: String) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        channel(manager)
        val notification = Notification.Builder(context, CHANNEL).setSmallIcon(R.drawable.ic_yap_foreground)
            .setContentTitle("Reply not sent").setContentText("Open Yap to send it")
            .setVisibility(Notification.VISIBILITY_SECRET).setGroup(GROUP).setContentIntent(openChat(context, chat)).setAutoCancel(true).build()
        runCatching { manager.notify(notificationId(chat), notification) }
    }
}

/** Sends a reply typed into a notification: exactly what the person typed, to the chat the notification belongs to. */
class ReplyReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val chat = intent.getStringExtra(ChatAlerts.EXTRA_CHAT) ?: return
        val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(ChatAlerts.REPLY_KEY)?.toString()?.trim().orEmpty()
        if (text.isEmpty() || !(chat.startsWith("secure:") || chat.startsWith("group:"))) return
        val pending = goAsync()
        val app = context.applicationContext as Application
        val model = SecureModel.get(app)
        val group = chat.startsWith("group:")
        val id = chat.substringAfter(':')
        model.sendReply(id, group, text) { sent ->
            if (sent) { if (group) model.markGroupRead(id) else model.markRead(id); ChatAlerts.clear(app, chat) } else ChatAlerts.replyFailed(app, chat)
            pending.finish()
        }
    }
}
