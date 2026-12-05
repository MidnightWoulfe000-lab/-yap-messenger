package org.yapmessenger.app

import android.view.View
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * For a full-screen `Dialog`, call this inside the dialog's content. Phones place a dialog window differently (on Android 15 it sits below
 * the status bar at full screen height, so its bottom hangs under the gesture bar) and report no bar sizes inside it. So the window is
 * measured, and this returns a modifier to put on the dialog's root plus how much of the top and bottom the status and navigation bars
 * really cover. [activityView] is `LocalView.current.rootView` taken outside the dialog.
 */
@Composable
internal fun rememberDialogBarCover(activityView: View): Pair<Modifier, Pair<Dp, Dp>> {
    val density = LocalDensity.current
    val dialogView = LocalView.current
    var covered by remember { mutableStateOf(0.dp to 0.dp) }
    val measure = Modifier.onGloballyPositioned { coordinates ->
        val insets = ViewCompat.getRootWindowInsets(activityView)
        val statusPx = insets?.getInsets(WindowInsetsCompat.Type.statusBars())?.top ?: 0
        val navigationPx = insets?.getInsets(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0
        val screen = IntArray(2).also { activityView.getLocationOnScreen(it) }
        val mine = IntArray(2).also { dialogView.getLocationOnScreen(it) }
        val top = mine[1] - screen[1] + coordinates.positionInWindow().y.toInt()
        val bottom = top + coordinates.size.height
        val topCovered = (statusPx - top).coerceAtLeast(0)
        val bottomCovered = (bottom - (activityView.height - navigationPx)).coerceAtLeast(0)
        val next = with(density) { topCovered.toDp() to bottomCovered.toDp() }
        if (next != covered) covered = next
    }
    return measure to covered
}
