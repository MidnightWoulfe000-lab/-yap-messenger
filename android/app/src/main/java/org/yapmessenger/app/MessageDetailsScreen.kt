package org.yapmessenger.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private enum class JourneyStepState { DONE, PENDING, FAILED }

private data class JourneyStep(
    val title: String,
    val detail: String,
    val time: String = "",
    val state: JourneyStepState
)

@Composable
internal fun MessageDetailsScreen(message: ChatMessage, preview: Boolean, back: () -> Unit) {
    val route = messageRoute(message, preview)
    val delivered = message.recipientReceiptAt != null
    val steps = if (message.mine) {
        val sentTitle = when {
            preview -> "Queued"
            message.secure || message.group -> "Encrypted & queued"
            else -> "Queued"
        }
        val sentDetail = when {
            preview -> "Prepared on your phone"
            message.group -> "Sealed with the group's sending key"
            message.secure -> "Sealed with your paired key"
            else -> "Prepared on your phone"
        }
        val hopStep = when {
            message.failureReason != null -> JourneyStep(
                title = "Send interrupted",
                detail = message.failureReason,
                state = JourneyStepState.FAILED
            )
            message.acknowledgedAt != null -> JourneyStep(
                title = when {
                    message.group -> "Sent"
                    preview && route is MessageRoute.Relayed -> "Relayed along mesh"
                    preview -> "Sent to peer"
                    message.secure -> "Handed to mesh or relay"
                    else -> "Handed to mesh or relay"
                },
                detail = when {
                    message.group -> "Taken by a nearby phone or relay"
                    preview -> route.describe(true)
                    message.secure -> "Accepted by a nearby phone or relay"
                    else -> "Accepted by a nearby phone or relay"
                },
                time = messageTime(message.acknowledgedAt),
                state = JourneyStepState.DONE
            )
            else -> JourneyStep(
                title = "Waiting for a connection",
                detail = "Saved on this phone until a peer or relay is in range",
                state = JourneyStepState.PENDING
            )
        }
        val deliveryStep = if (message.group) {
            null // Groups have no delivery receipts: a small note says so instead of a step.
        } else if (message.recipientReceiptAt != null) {
            JourneyStep(
                title = "Delivered",
                detail = "Recipient's phone confirmed receipt",
                time = messageTime(message.recipientReceiptAt),
                state = JourneyStepState.DONE
            )
        } else {
            JourneyStep(
                title = "Delivery not confirmed",
                detail = if (message.acknowledgedAt != null) "No receipt from recipient's phone yet" else "Pending handoff and receipt",
                state = JourneyStepState.PENDING
            )
        }
        listOfNotNull(
            JourneyStep(sentTitle, sentDetail, messageTime(message.createdAt), JourneyStepState.DONE),
            hopStep,
            deliveryStep
        )
    } else {
        listOf(
            JourneyStep(
                title = when {
                    message.group -> "Group member"
                    message.secure -> "Authenticated sender"
                    preview -> "From sample contact"
                    else -> "Sender not shown"
                },
                detail = when {
                    message.group -> "Opened with their group sending key"
                    message.secure -> "Verified against your paired key"
                    preview -> route.describe(true)
                    else -> "Verified against your paired key"
                },
                state = if (message.secure || message.group || preview) JourneyStepState.DONE else JourneyStepState.PENDING
            ),
            JourneyStep(
                title = "Received on this phone",
                detail = if (message.group) "Saved locally" else if (message.secure) "Saved locally · receipt queued" else "Illustrative sample",
                time = messageTime(message.createdAt),
                state = JourneyStepState.DONE
            )
        )
    }

    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(200.dp)
                .background(Brush.verticalGradient(listOf(Lime.copy(alpha = 0.08f), Color.Transparent)))
        )
        Column(Modifier.fillMaxSize()) {
            PageHeader("Message journey", back)
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp)
            ) {
                MessagePreviewBlock(message)

                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    SectionLabel("TIMELINE")
                    Column {
                        steps.forEachIndexed { index, step ->
                            JourneyTimelineRow(step = step, isLast = index == steps.lastIndex)
                        }
                    }
                    if (message.group && message.mine) InlineNote("No delivery receipts in groups.")
                }

                HorizontalDivider(color = Surface2.copy(alpha = 0.45f))

                Column {
                    SectionLabel("DETAILS", Modifier.padding(bottom = 6.dp))
                    OpenRow(
                        title = "Route",
                        subtitle = route.describe(preview),
                        icon = Icons.Outlined.Hub,
                        iconTint = if (route == MessageRoute.Unknown || route == MessageRoute.NotKnownWhenSent) Soft else Lime
                    )
                    HorizontalDivider(color = Surface2.copy(alpha = 0.35f))
                    OpenRow(
                        title = if (message.secure) "End-to-end encrypted" else "Sample preview",
                        subtitle = if (message.secure) "Keys and message history stay on your phones"
                        else if (preview) "Illustrative route and delivery states"
                        else "Illustrative route and delivery states",
                        icon = if (message.secure) Icons.Outlined.Lock else Icons.Outlined.Science,
                        iconTint = if (message.secure) Lime else Soft
                    )
                }

                HorizontalDivider(color = Surface2.copy(alpha = 0.45f))

                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    InlineNote(
                        when {
                            message.mine && delivered -> "Delivery confirms the recipient's phone received it. Yap does not send read receipts."
                            message.mine && message.group -> "Sent means a nearby phone or relay took it. It does not confirm that anyone has it, or has read it."
                            message.mine && message.secure -> "Being handed to a peer or relay does not confirm the recipient has it, or has read it."
                            message.secure -> "A delivery receipt was queued once this phone saved the message. Whether you read it is never shared."
                            else -> "This records that your phone received it. No read receipt was sent."
                        }
                    )
                    if (route == MessageRoute.Unknown) {
                        InlineNote("Yap doesn't yet record which phones carried a message, so the hop path isn't shown for live messages.")
                    }
                }
                Spacer(Modifier.height(24.dp))
            }
        }
    }
}

@Composable
private fun SectionLabel(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        color = Soft.copy(alpha = 0.7f),
        style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 1.2.sp, fontWeight = FontWeight.SemiBold),
        modifier = modifier
    )
}

@Composable
private fun MessagePreviewBlock(message: ChatMessage) {
    val file = message.fileName != null
    val bubble = RoundedCornerShape(
        topStart = 20.dp,
        topEnd = 20.dp,
        bottomStart = if (message.mine) 20.dp else 6.dp,
        bottomEnd = if (message.mine) 6.dp else 20.dp
    )
    val container = RoundedCornerShape(20.dp)
    Box(
        Modifier.fillMaxWidth()
            .clip(container)
            .background(Color(0xFF0D111A), container)
            .border(1.dp, Surface2.copy(alpha = 0.55f), container)
            .padding(16.dp)
    ) {
        val align = if (message.mine) Alignment.CenterEnd else Alignment.CenterStart
        if (file) {
            Row(
                Modifier.align(align)
                    .widthIn(max = 280.dp)
                    .clip(bubble)
                    .background(Color(0xFF161C2B), bubble)
                    .border(1.dp, Blue.copy(alpha = 0.5f), bubble)
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically
            ) {
                Box(
                    Modifier.size(40.dp).background(Blue, RoundedCornerShape(12.dp)),
                    contentAlignment = Alignment.Center
                ) {
                    Icon(Icons.Outlined.Description, null, tint = White, modifier = Modifier.size(22.dp))
                }
                Spacer(Modifier.width(12.dp))
                Column {
                    Text(message.fileName, color = White, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                    if (!message.fileSize.isNullOrEmpty()) {
                        Text(message.fileSize, color = Soft, style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
        } else {
            Box(
                Modifier.align(align)
                    .widthIn(max = 280.dp)
                    .clip(bubble)
                    .then(
                        if (message.mine) Modifier.background(LimeBrush, bubble)
                        else Modifier.background(Color(0xFF161C2B), bubble).border(1.dp, Color.White.copy(alpha = 0.08f), bubble)
                    )
                    .padding(horizontal = 15.dp, vertical = 10.dp)
            ) {
                Text(
                    message.body,
                    color = if (message.mine) Ink else White,
                    style = MaterialTheme.typography.bodyLarge.copy(
                        fontWeight = if (message.mine) FontWeight.Medium else FontWeight.Normal
                    )
                )
            }
        }
    }
}

@Composable
private fun JourneyTimelineRow(step: JourneyStep, isLast: Boolean) {
    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
        Canvas(Modifier.width(24.dp).fillMaxHeight()) {
            val cx = size.width / 2f
            val cy = 12.dp.toPx()
            val dotRadius = 5.5.dp.toPx()
            if (!isLast) {
                val lineColor = if (step.state == JourneyStepState.DONE) Lime.copy(alpha = 0.45f) else Surface2
                drawLine(
                    color = lineColor,
                    start = Offset(cx, cy + dotRadius + 3.dp.toPx()),
                    end = Offset(cx, size.height + 2.dp.toPx()),
                    strokeWidth = 2.dp.toPx()
                )
            }
            when (step.state) {
                JourneyStepState.DONE -> {
                    drawCircle(Lime.copy(alpha = 0.18f), radius = dotRadius + 4.dp.toPx(), center = Offset(cx, cy))
                    drawCircle(Lime, radius = dotRadius, center = Offset(cx, cy))
                }
                JourneyStepState.FAILED -> {
                    drawCircle(Coral.copy(alpha = 0.18f), radius = dotRadius + 4.dp.toPx(), center = Offset(cx, cy))
                    drawCircle(Coral, radius = dotRadius, center = Offset(cx, cy))
                }
                JourneyStepState.PENDING -> {
                    drawCircle(Ink, radius = dotRadius, center = Offset(cx, cy))
                    drawCircle(
                        Soft.copy(alpha = 0.55f),
                        radius = dotRadius,
                        center = Offset(cx, cy),
                        style = androidx.compose.ui.graphics.drawscope.Stroke(1.8.dp.toPx())
                    )
                }
            }
        }
        Spacer(Modifier.width(12.dp))
        Column(
            Modifier.weight(1f).padding(top = 2.dp, bottom = if (isLast) 4.dp else 20.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    step.title,
                    color = when (step.state) {
                        JourneyStepState.DONE -> White
                        JourneyStepState.FAILED -> Coral
                        JourneyStepState.PENDING -> Soft
                    },
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f)
                )
                if (step.time.isNotEmpty()) {
                    Text(
                        step.time,
                        color = Soft.copy(alpha = 0.8f),
                        style = MaterialTheme.typography.labelMedium
                    )
                }
            }
            Text(step.detail, color = Soft, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
internal fun MissingMessageScreen(back: () -> Unit) {
    Box(Modifier.fillMaxSize().background(Ink)) {
        Box(
            Modifier.fillMaxWidth().height(200.dp)
                .background(Brush.verticalGradient(listOf(Lime.copy(alpha = 0.08f), Color.Transparent)))
        )
        Column(Modifier.fillMaxSize()) {
            PageHeader("Message journey", back)
            InlineNote("This message is no longer in this session.", Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
        }
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun MessageDetailsScreenPreview() {
    val now = 1_760_000_000_000L
    YapTheme {
        MessageDetailsScreen(
            message = ChatMessage(
                mine = true,
                body = "Just reached the café, signal is steady over the mesh.",
                id = 1L,
                createdAt = now - 120_000L,
                acknowledgedAt = now - 95_000L,
                recipientReceiptAt = now - 60_000L,
                secure = true
            ),
            preview = false,
            back = {}
        )
    }
}

@Preview(showBackground = true, backgroundColor = 0xFF06080E)
@Composable
fun MessageDetailsScreenPendingPreview() {
    val now = 1_760_000_000_000L
    YapTheme {
        MessageDetailsScreen(
            message = ChatMessage(
                mine = true,
                body = "Are you still nearby?",
                id = 2L,
                createdAt = now - 30_000L,
                acknowledgedAt = now - 15_000L,
                secure = true
            ),
            preview = false,
            back = {}
        )
    }
}
