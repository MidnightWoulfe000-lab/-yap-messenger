package org.yapmessenger.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The group details screen shows a picture once this phone holds it, and a plain placeholder until then. */
@RunWith(AndroidJUnit4::class)
class GroupPhotoUiTest {
    @get:Rule val compose = createComposeRule()

    private fun group(have: Boolean) = SecureGroup("g1", 3, true, info = GroupInfoView(name = "Walkers", photoHash = "hash1", photoSize = 100, photoHave = have))

    @Test fun thePlaceholderShowsUntilThePictureArrivesThenThePictureShows() {
        val picture = android.graphics.Bitmap.createBitmap(4, 4, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
        var have by androidx.compose.runtime.mutableStateOf(false)
        var held by androidx.compose.runtime.mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null)
        compose.setContent {
            YapTheme {
                RealGroupDetailsContent(group(have), held, hideNames = false, messages = emptyList(), images = emptyMap(),
                    back = {}, message = {}, invite = {})
            }
        }
        compose.onNodeWithText("Walkers").assertExists()
        compose.onNodeWithTag("avatar-photo").assertDoesNotExist()
        // The picture arrives from another member: the engine reports it held and the phone decodes it.
        compose.runOnUiThread { held = picture; have = true }
        compose.onNodeWithTag("avatar-photo").assertExists()
    }
}
