package io.duolo.app

import androidx.activity.BackEventCompat
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp

/**
 * Drag the screen right from anywhere to go back, the page following the finger with the one under it showing, as in
 * most apps: past a third of the width, or flung right, it finishes; otherwise it slides back.
 *
 * The drag is fed to the activity's back dispatcher as a predictive back gesture, so the NavHost seeks its own pop
 * transition (and any back handler on the screen, such as an open sheet, gets it first). This also works where the
 * system's back gesture sends no progress (before Android 14, or with button navigation). Children that scroll
 * sideways (code blocks, terminal screens) take the drag first, since they consume it before this sees it.
 *
 * Goes on something that stays put while the page slides (the NavHost), so the drag is measured against the screen:
 * on the sliding page itself the page's own movement would take half of the finger's away.
 */
@Composable
fun Modifier.swipeBack(enabled: Boolean): Modifier {
    val dispatcher = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher ?: return this
    val fling = with(LocalDensity.current) { 400.dp.toPx() }
    val slop = with(LocalDensity.current) { 8.dp.toPx() }
    val drag = remember { SwipeBackDrag() }
    // The screen went while a drag was on it (popped from elsewhere, or a notification opened another): the back it
    // began is given up, so letting go later can't take another screen back.
    LaunchedEffect(enabled) { if (!enabled) drag.cancel(dispatcher) }
    DisposableEffect(Unit) { onDispose { drag.cancel(dispatcher) } }
    val state = rememberDraggableState { delta ->
        if (drag.leftward || drag.settling) return@rememberDraggableState
        if (!drag.started) {
            // Only a drag that starts rightwards goes back; one that starts leftward stays left alone even if it turns.
            // It begins a little way in: a back begun and given up within a frame or two (a tap that slid) left the
            // page a few pixels off.
            if (delta < 0f && drag.pending == 0f) {
                drag.leftward = true
                return@rememberDraggableState
            }
            drag.pending = (drag.pending + delta).coerceAtLeast(0f)
            if (drag.pending < slop || !dispatcher.hasEnabledCallbacks()) return@rememberDraggableState
            drag.started = true
            drag.x = 0f
            dispatcher.dispatchOnBackStarted(BackEventCompat(0f, 0f, 0f, BackEventCompat.EDGE_LEFT))
        }
        drag.x = (drag.x + delta).coerceIn(0f, drag.width)
        dispatcher.dispatchOnBackProgressed(BackEventCompat(drag.x, 0f, drag.progress(), BackEventCompat.EDGE_LEFT))
    }
    return onSizeChanged { drag.width = it.width.toFloat().coerceAtLeast(1f) }.draggable(
        state,
        Orientation.Horizontal,
        enabled = enabled,
        onDragStarted = {
            drag.pending = 0f
            drag.leftward = false
        },
        onDragStopped = { velocity ->
            if (drag.started) {
                drag.started = false
                if (velocity > fling || (velocity > -fling && drag.x > drag.width / 3)) {
                    dispatcher.onBackPressed()
                } else {
                    drag.settling = true
                    // The page slides back here, not in the NavHost: its own slide back after a cancel can lose its last
                    // step to a seek still under way (a quick short flick), leaving the page a few pixels off.
                    try {
                        animate(drag.x, 0f, animationSpec = tween(((drag.x / drag.width) * 260).toInt().coerceAtLeast(0))) { x, _ ->
                            drag.x = x
                            dispatcher.dispatchOnBackProgressed(BackEventCompat(x, 0f, drag.progress(), BackEventCompat.EDGE_LEFT))
                        }
                        repeat(2) { withFrameNanos {} }
                    } finally {
                        drag.cancel(dispatcher)
                    }
                }
            }
        },
    )
}

private class SwipeBackDrag {
    var started = false
    /** Sliding back after a drag let go short: the back is given up once the page is home. */
    var settling = false
    /** This drag began leftward: it never goes back. */
    var leftward = false
    /** How far right the drag has gone before the back begins. */
    var pending = 0f
    var x = 0f
    var width = 1f

    /** Gives up the back under way, if any. */
    fun cancel(dispatcher: OnBackPressedDispatcher) {
        pending = 0f
        if (!started && !settling) return
        started = false
        settling = false
        dispatcher.dispatchOnBackCancelled()
    }

    /**
     * The progress that puts the page under the finger: the NavHost seeks its pop transition by time, and that
     * transition eases ([FastOutSlowInEasing], tween's default), so this inverts the easing.
     */
    fun progress(): Float {
        val target = (x / width).coerceIn(0f, 1f)
        var low = 0f
        var high = 1f
        repeat(16) {
            val mid = (low + high) / 2
            if (FastOutSlowInEasing.transform(mid) < target) low = mid else high = mid
        }
        return (low + high) / 2
    }
}
