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
    val attachment: AttachmentRef? = null
)

/** An attachment as the endpoint reports it. [state] is 0 when it is not in the store, 1 receiving, 3 ready. */
internal data class AttachmentRef(
    val id: String, val kind: Int, val name: String, val mime: String, val size: Long,
    val state: Int = 0, val received: Long = 0, val encryptedSize: Long = 0
) {
    val ready get() = state == 3
}

/** The file name that marks a profile photo sent automatically after pairing. */
internal const val AvatarFileName = "yap-avatar"
