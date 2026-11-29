package org.yapmessenger.app

import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

// Yap uses rounded rectangles, not pills. Material 3 buttons are fully rounded and that shape
// cannot be themed, so these same-package versions take priority over the star import.
internal val YapButtonShape = RoundedCornerShape(16.dp)

// Material's disabled colours (12% / 38% opacity) fall below 3:1 on the dark surface, so a disabled
// button looked broken. These keep it clearly inactive but readable.
@Composable
internal fun Button(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, content: @Composable RowScope.() -> Unit) =
    androidx.compose.material3.Button(onClick = onClick, modifier = modifier, enabled = enabled, shape = YapButtonShape,
        colors = androidx.compose.material3.ButtonDefaults.buttonColors(disabledContainerColor = Surface2, disabledContentColor = Soft), content = content)

@Composable
internal fun OutlinedButton(onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, content: @Composable RowScope.() -> Unit) =
    androidx.compose.material3.OutlinedButton(onClick = onClick, modifier = modifier, enabled = enabled, shape = YapButtonShape,
        colors = androidx.compose.material3.ButtonDefaults.outlinedButtonColors(disabledContentColor = Soft), content = content)
