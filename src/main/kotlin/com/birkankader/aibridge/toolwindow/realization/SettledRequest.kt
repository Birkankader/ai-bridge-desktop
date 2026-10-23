package com.birkankader.aibridge.toolwindow.realization

/**
 * Turns a stream of activity (mouse motion over the panel) into one [request] once the
 * activity pauses for [quietMillis], or one every [maxWaitMillis] while it keeps going.
 *
 * Each repaint nudge makes CEF re-deliver the whole view, which in OSR is a full-frame
 * copy into Swing on the EDT. Asking for one at the scheduler's rate limit for as long
 * as the mouse moves paid that copy four times a second; a ghost only needs one frame
 * after things stop changing. [activity] is a field write, so calling it for every
 * motion event costs nothing.
 *
 * EDT only. [scheduleDelay] returns a cancellation callback; clock and timers are
 * injectable so the timing can be verified without Swing.
 */
internal class SettledRequest(
    private val scheduleDelay: (Long, () -> Unit) -> (() -> Unit),
    private val request: () -> Unit,
    private val nanoTime: () -> Long = System::nanoTime,
    private val quietMillis: Long = QUIET_MS,
    private val maxWaitMillis: Long = MAX_WAIT_MS,
) {
    private var firstActivityNanos: Long? = null
    private var lastActivityNanos = 0L
    private var cancelDelay: (() -> Unit)? = null
    private var disposed = false

    init {
        require(quietMillis > 0 && maxWaitMillis >= quietMillis)
    }

    fun activity() {
        if (disposed) return
        val now = nanoTime()
        lastActivityNanos = now
        if (firstActivityNanos == null) {
            firstActivityNanos = now
            cancelDelay = scheduleDelay(quietMillis) { check() }
        }
    }

    private fun check() {
        cancelDelay = null
        val first = firstActivityNanos ?: return
        if (disposed) return
        val now = nanoTime()
        val quietLeft = quietMillis * 1_000_000 - (now - lastActivityNanos)
        val maxWaitLeft = maxWaitMillis * 1_000_000 - (now - first)
        if (quietLeft <= 0 || maxWaitLeft <= 0) {
            firstActivityNanos = null
            request()
            return
        }
        // Round up so a timer cannot fire early because of conversion.
        cancelDelay = scheduleDelay((minOf(quietLeft, maxWaitLeft) + 999_999) / 1_000_000) { check() }
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        cancelDelay?.invoke()
        cancelDelay = null
        firstActivityNanos = null
    }

    companion object {
        /** Same pause and ceiling as the page's scroll/send reporter (RepaintNudgeBridge.kt). */
        const val QUIET_MS = 150L
        const val MAX_WAIT_MS = 1000L
    }
}
