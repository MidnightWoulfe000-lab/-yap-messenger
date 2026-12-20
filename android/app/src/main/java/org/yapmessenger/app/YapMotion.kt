package org.yapmessenger.app

import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext

/**
 * The one set of motion rules for Yap (see "Motion" in docs/design-system.md). Every animation takes its
 * duration, easing and spring from here, and asks [yapMotionAllowed] whether it may move at all.
 *
 * With motion off there are no slides, springs or scales: changes are instant and loops show a still frame.
 */
internal object YapMotion {
    /** Press, small state change, toggle, a small thing leaving. */
    const val Quick = 120
    /** Fades, scrims, expand and collapse, menus, list items. */
    const val Standard = 200
    /** A page pushed on or taken off: the fade part. */
    const val Page = 280
    /** A sheet or page leaving downwards. */
    const val SheetExit = 240

    /** Things arriving decelerate. */
    val Enter: Easing = FastOutSlowInEasing
    /** Things leaving accelerate. */
    val Exit: Easing = FastOutLinearInEasing
    /** Loops only. */
    val Ambient: Easing = LinearEasing

    /** The launch logo's own two curves. They are not FastOutSlowIn on purpose: swapping them would change the look of the launch. */
    val LaunchEntrance: Easing = androidx.compose.animation.core.CubicBezierEasing(.22f, .66f, .33f, 1f)
    val LaunchTravel: Easing = androidx.compose.animation.core.CubicBezierEasing(.24f, .76f, .24f, 1f)

    /** How dark the scrim behind a sheet or menu is. */
    const val ScrimAlpha = 0.55f

    /** The one spring: sheets rising, the chat stage expanding, the Settings pull releasing, the shared avatar. */
    fun <T> sheetSpring(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)

    fun <T> enterTween(ms: Int = Standard): FiniteAnimationSpec<T> = tween(ms, easing = Enter)
    fun <T> exitTween(ms: Int = Quick): FiniteAnimationSpec<T> = tween(ms, easing = Exit)

    /** How far behind a page pushed on top of it dims. */
    const val BehindAlpha = 0.6f

    // ------------------------------------------------------------------ enter and exit pairs

    /** Push: the sheet rises. The page behind it fades (see [pageBehind]). */
    fun sheetEnter(): EnterTransition = slideInVertically(sheetSpring()) { it }
    /** Back is the exact reverse of push: the sheet drops. */
    fun sheetExit(): ExitTransition = slideOutVertically(exitTween(SheetExit)) { it }

    /** The whole new page fading in as it is pushed on. */
    fun pushIn(): EnterTransition = fadeIn(enterTween(Page))
    /** The page under a push dims to [BehindAlpha] instead of vanishing. */
    fun pageBehind(): ExitTransition = fadeOut(enterTween(Page), targetAlpha = BehindAlpha)
    /** Back: the page underneath returns from [BehindAlpha]. */
    fun pageReturn(): EnterTransition = fadeIn(enterTween(Page), initialAlpha = BehindAlpha)
    /** Back: the page being closed fades while its sheet drops. */
    fun popOut(): ExitTransition = fadeOut(exitTween(Page))

    /** Sibling switch (onboarding steps; the lock screen; the swap into the app). */
    fun siblingIn(): EnterTransition = fadeIn(enterTween(Standard))
    fun siblingOut(): ExitTransition = fadeOut(exitTween(Quick))

    /** A modal sheet's scrim. */
    fun scrimIn(): EnterTransition = fadeIn(enterTween(Standard))
    fun scrimOut(): ExitTransition = fadeOut(exitTween(Standard))

    /** A list item, a filter row or a small bar appearing or leaving. */
    fun itemIn(): EnterTransition = fadeIn(enterTween(Standard))
    fun itemOut(): ExitTransition = fadeOut(exitTween(Quick))

    /** The "+" menu: fade with a small slide, staggered on the way in, quick and together on the way out. */
    fun menuIn(order: Int): EnterTransition =
        fadeIn(tween(Standard, delayMillis = order * 40, easing = Enter)) + slideInVertically(tween(Standard, delayMillis = order * 40, easing = Enter)) { it / 3 }
    fun menuOut(): ExitTransition = fadeOut(exitTween(Quick))

    /** Expand and collapse rows. */
    fun expandIn(): EnterTransition = expandVertically(enterTween(Standard)) + fadeIn(enterTween(Standard))
    fun expandOut(): ExitTransition = shrinkVertically(exitTween(Quick)) + fadeOut(exitTween(Quick))

    /** Press feedback for icons that turn or toggle. Buttons keep Material's ripple. */
    fun <T> press(): FiniteAnimationSpec<T> = enterTween(Quick)

    /** Applies [enter] and [exit] only while motion is allowed; otherwise nothing animates. */
    fun enterOr(motion: Boolean, enter: () -> EnterTransition): EnterTransition = if (motion) enter() else EnterTransition.None
    fun exitOr(motion: Boolean, exit: () -> ExitTransition): ExitTransition = if (motion) exit() else ExitTransition.None
}

/**
 * Whether motion is allowed, provided once near the top of the app by [ProvideYapMotion]. Null means nothing
 * provided it (a preview or a test of one screen), and [yapMotionAllowed] falls back to Android's own setting.
 */
internal val LocalYapMotion = compositionLocalOf<Boolean?> { null }

/** True only when Yap's Reduce motion switch is off and Android's animator duration scale is above zero. Read live. */
@Composable
internal fun yapMotionAllowed(): Boolean {
    val provided = LocalYapMotion.current
    return provided ?: systemMotionEnabled()
}

/** Provides [yapMotionAllowed] to everything inside, combining the in-app switch with Android's animator scale. */
@Composable
internal fun ProvideYapMotion(reduceMotion: Boolean, content: @Composable () -> Unit) {
    val system = systemMotionEnabled()
    CompositionLocalProvider(LocalYapMotion provides (!reduceMotion && system), content)
}

/** Android's "animator duration scale" above zero (Remove animations turns it off). Observed, so a change shows at once. */
@Composable
internal fun systemMotionEnabled(): Boolean {
    val resolver = LocalContext.current.contentResolver
    fun enabled() = Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) > 0f
    var enabled by remember(resolver) { mutableStateOf(enabled()) }
    DisposableEffect(resolver) {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) { enabled = enabled() }
        }
        resolver.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE), false, observer)
        onDispose { resolver.unregisterContentObserver(observer) }
    }
    return enabled
}

// ---------------------------------------------------------------------- screen levels

/** How a screen change moves: a push rises over the old screen, a pop is its exact reverse, a sibling switch fades. */
internal enum class ScreenMove { Sibling, Push, Pop }

/**
 * The fixed level of each screen. Motion depends only on these levels, never on where the person came from, so Back is always the exact
 * reverse of Open. Chats (level 0) is the only root; every other page is pushed on top of a lower level.
 */
internal fun screenLevel(screen: String): Int = when (screen) {
    "chats" -> 0
    "settings", "conversation", "group_join", "group_create", "flare" -> 1
    "network", "pairing", "profile", "preference", "details", "group", "contact_identity" -> 2
    "connections", "licences", "relays", "group_settings", "group_edit", "group_invite", "backup" -> 3
    "wakeups", "advanced_connections" -> 4
    else -> 0
}

internal fun screenMove(from: String, to: String): ScreenMove {
    val a = screenLevel(from)
    val b = screenLevel(to)
    return when {
        b > a -> ScreenMove.Push
        b < a -> ScreenMove.Pop
        else -> ScreenMove.Sibling
    }
}

/**
 * Which part of a sheet moves in the current screen change: it rises only when its screen is pushed on, and drops only when its screen is
 * popped. A screen sitting under a push or arriving from a pop never moves its own sheet; it only fades.
 */
internal data class SheetMotion(val rises: Boolean, val drops: Boolean)

internal fun sheetMotion(shown: String, from: String, to: String): SheetMotion {
    if (from == to) return SheetMotion(rises = false, drops = false)
    return SheetMotion(
        rises = shown == to && screenMove(from, to) == ScreenMove.Push,
        drops = shown == from && screenMove(from, to) == ScreenMove.Pop
    )
}

/** Set by YapApp for the screen being shown, null when motion is off so nothing below animates. */
internal val LocalSheetMotion = compositionLocalOf { SheetMotion(rises = false, drops = false) }

/** A sheet that springs up from the bottom when its screen is pushed on, and drops away when it is popped. */
@Composable
internal fun Modifier.riseFromBottom(): Modifier {
    val screen: AnimatedVisibilityScope = LocalScreenAnimation.current ?: return this
    val sheet = LocalSheetMotion.current
    return with(screen) {
        this@riseFromBottom.animateEnterExit(
            enter = if (sheet.rises) YapMotion.sheetEnter() else EnterTransition.None,
            exit = if (sheet.drops) YapMotion.sheetExit() else ExitTransition.None
        )
    }
}

/**
 * Lets a lazy list item fade in and out, and slide to its new place when the list changes ([placement]). Instant with motion off.
 * The message list passes `placement = false`: items only fade, so the scroll position is never disturbed.
 */
@Composable
internal fun androidx.compose.foundation.lazy.LazyItemScope.yapAnimateItem(placement: Boolean = true): Modifier =
    if (yapMotionAllowed()) Modifier.animateItem(
        fadeInSpec = YapMotion.enterTween(), placementSpec = if (placement) YapMotion.enterTween() else null, fadeOutSpec = YapMotion.exitTween()
    ) else Modifier.animateItem(fadeInSpec = null, placementSpec = null, fadeOutSpec = null)
