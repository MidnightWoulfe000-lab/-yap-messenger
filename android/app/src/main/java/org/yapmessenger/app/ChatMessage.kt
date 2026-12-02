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
    /** In a group, the message's id in the endpoint (needed to delete it on this phone). */
    val gid: String? = null
)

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
