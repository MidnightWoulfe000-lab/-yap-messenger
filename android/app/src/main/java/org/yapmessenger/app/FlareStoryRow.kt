package org.yapmessenger.app

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max

/** The circles at the top of Chats and what tapping them does. Null instead of this hides the row. */
internal class FlareRowModel(
    val stories: FlareStories,
    val openCamera: () -> Unit,
    val openPage: () -> Unit,
    val open: (String) -> Unit
)

/** A circle with its ring; the picture inside is smaller, leaving a gap. */
private val CircleSize = 64.dp
private const val PictureSize = 54
/** A thick bright ring for something new and a thin grey one when all has been seen, so that colour is not the only sign. */
private val NewRing = 3.dp
private val SeenRing = 1.5.dp
private val NameWidth = 72.dp
/**
 * The plus badge's 48 dp target sits below the circle's own: the circle keeps the top 48 dp, and the badge takes the 48 dp under it,
 * against the right edge. Nothing reaches outside the circle's column, so the circles stay evenly spaced.
 */
private val BadgeTop = 48.dp
private val BadgeTarget = 48.dp
private val BadgeSize = 24.dp

@Composable
internal fun FlareStoryRow(
    model: FlareRowModel,
    myName: String,
    myColour: Color,
    myPhoto: ImageBitmap?,
    myAvatar: AvatarSpec?,
    /** A friend's chat on this phone, for their name and picture; null when there is none. */
    friendChat: (String) -> ChatSummary?
) {
    val stories = model.stories
    // Names get wider with larger text, so that they are not cut to a letter or two.
    val width = max(CircleSize, NameWidth * LocalDensity.current.fontScale.coerceIn(1f, 1.6f))
    LazyRow(
        Modifier.fillMaxWidth().testTag("flare-row"),
        contentPadding = PaddingValues(start = 14.dp, end = 14.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp)
    ) {
        item(key = OwnStoryKey) { OwnCircle(model, width, myName, myColour, myPhoto, myAvatar) }
        stories.nearby?.let { group ->
            // Nothing of any stranger is drawn here: no picture and no name, only how many there are.
            item(key = NearbyStoryKey) {
                val unseen = stories.unseenIn(group)
                Story("Nearby ${group.posts.size}", nearbyStoryDescription(group.posts.size, unseen), "flare-story-nearby", width, unseen > 0, BlueGlow, { model.open(group.key) }) {
                    Box(Modifier.size(PictureSize.dp).background(YapSheetPalette.StageCard, CircleShape), contentAlignment = Alignment.Center) {
                        Icon(Icons.Outlined.Bolt, null, tint = YapSheetPalette.StageText, modifier = Modifier.size(28.dp))
                    }
                }
            }
        }
        items(stories.friends, key = { it.key }) { group ->
            val chat = friendChat(group.posterId)
            val name = chat?.name ?: group.posts.last().posterName
            val unseen = stories.unseenIn(group)
            Story(name, friendStoryDescription(name, unseen), "flare-story-${group.posterId}", width, unseen > 0, Lime, { model.open(group.key) }) {
                YapAvatar(name, size = PictureSize, photo = chat?.photo)
            }
        }
    }
}

private fun Modifier.ring(unseen: Boolean, colour: Color, seen: Color) =
    border(if (unseen) NewRing else SeenRing, if (unseen) colour else seen, CircleShape)

@Composable
private fun StoryName(name: String, width: Dp) = Text(
    name, color = YapSheetPalette.StageText, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
    textAlign = TextAlign.Center, modifier = Modifier.width(width)
)

@Composable
private fun Story(name: String, description: String, tag: String, width: Dp, unseen: Boolean, colour: Color, open: () -> Unit, picture: @Composable () -> Unit) {
    Column(
        Modifier.width(width).clickable(role = Role.Button, onClickLabel = "Watch", onClick = open).testTag(tag)
            .semantics { contentDescription = description },
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Column(Modifier.clearAndSetSemantics {}, horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.size(CircleSize).ring(unseen, colour, YapSheetPalette.StageMuted.copy(alpha = 0.55f)).testTag("$tag-${if (unseen) "new" else "seen"}"), contentAlignment = Alignment.Center) { picture() }
            Spacer(Modifier.height(4.dp))
            StoryName(name, width)
        }
    }
}

/**
 * Your own circle. With nothing posted it opens the camera. With flares of your own it plays them, and the plus badge opens the
 * camera. Holding it opens the Flare page.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun OwnCircle(model: FlareRowModel, width: Dp, myName: String, myColour: Color, myPhoto: ImageBitmap?, myAvatar: AvatarSpec?) {
    val own = model.stories.own
    val description = if (own == null) "Your flare, take a photo or clip"
        else "Your flare, watch your ${own.posts.size} ${if (own.posts.size == 1) "flare" else "flares"}"
    val tap = { if (own == null) model.openCamera() else model.open(OwnStoryKey) }
    Box(Modifier.width(width)) {
        Column(
            Modifier.width(width)
                .combinedClickable(role = Role.Button, onClickLabel = if (own == null) "Open the camera" else "Watch",
                    onLongClickLabel = "Open Flare settings", onLongClick = model.openPage, onClick = tap)
                .testTag("flare-story-own")
                .semantics {
                    contentDescription = description
                    customActions = listOf(CustomAccessibilityAction("Open Flare settings") { model.openPage(); true })
                },
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Column(Modifier.clearAndSetSemantics {}, horizontalAlignment = Alignment.CenterHorizontally) {
                Box(
                    Modifier.size(CircleSize).then(if (own != null) Modifier.ring(false, Lime, YapSheetPalette.StageMuted.copy(alpha = 0.55f)) else Modifier),
                    contentAlignment = Alignment.Center
                ) { YapAvatar(myName, size = PictureSize, tint = myColour, photo = myPhoto, avatar = myAvatar) }
                Spacer(Modifier.height(4.dp))
                StoryName("Your flare", width)
            }
        }
        // With nothing posted the badge only marks the circle; with flares of your own it is the way to the camera.
        Box(
            Modifier.offset(x = width - BadgeTarget, y = BadgeTop).size(BadgeTarget)
                .then(
                    if (own == null) Modifier
                    else Modifier.clickable(role = Role.Button, onClickLabel = "Open the camera", onClick = model.openCamera)
                        .testTag("flare-story-add").semantics { contentDescription = "Take a new flare" }
                )
        ) {
            Box(
                // At the circle's lower right, wherever the circle sits in a column widened by large text.
                Modifier.offset(x = BadgeTarget - BadgeSize - (width - CircleSize) / 2 + 4.dp, y = (-4).dp).size(BadgeSize).background(Lime, CircleShape).border(2.dp, YapSheetPalette.StageInk, CircleShape),
                contentAlignment = Alignment.Center
            ) { Icon(Icons.Rounded.Add, null, tint = Ink, modifier = Modifier.size(18.dp)) }
        }
    }
}
