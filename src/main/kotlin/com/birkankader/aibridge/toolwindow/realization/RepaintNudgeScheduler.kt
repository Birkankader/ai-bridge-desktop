package com.birkankader.aibridge.toolwindow.realization

import java.util.concurrent.atomic.AtomicBoolean

/**
 * Coalesces page, mouse and backup requests into one pending EDT repaint. A burst
 * gets an immediate first repaint and one trailing repaint at the shared rate
 * limit. Neither the callback thread nor the EDT waits for the interval.
 *
 * [dispatch] must enqueue onto the EDT; [scheduleDelay] is called on the EDT and
 * returns an EDT-only cancellation callback. Clock and queues are injectable so
 * concurrency, trailing work and disposal can be verified without JCEF.
 */
internal class RepaintNudgeScheduler(
    private val dispatch: (() -> Unit) -> Unit,
    private val scheduleDelay: (Long, () -> Unit) -> (() -> Unit),
    private val repaint: () -> Unit,
    private val nanoTime: () -> Long = System::nanoTime,
    private val minimumGapMillis: Long = 250,
) {
    private val disposed = AtomicBoolean(false)
    private val pending = AtomicBoolean(false)
    // Accessed only on the EDT after dispatch.
    private var lastRepaintNanos: Long? = null
    private var cancelDelay: (() -> Unit)? = null

    init {
        require(minimumGapMillis > 0)
    }

    fun request() {
        if (disposed.get() || !pending.compareAndSet(false, true)) return
        try {
            dispatch { drain() }
        } catch (e: Exception) {
            pending.set(false)
            throw e
        }
    }

    private fun drain() {
        cancelDelay = null
        if (disposed.get()) {
            pending.set(false)
            return
        }
        val now = nanoTime()
        val remaining = lastRepaintNanos?.let {
            (minimumGapMillis * 1_000_000 - (now - it)).coerceAtLeast(0)
        } ?: 0
        if (remaining > 0) {
            try {
                // Round up so a timer cannot repaint early because of conversion.
                cancelDelay = scheduleDelay((remaining + 999_999) / 1_000_000) { drain() }
            } catch (e: Exception) {
                pending.set(false)
                throw e
            }
            return
        }
        lastRepaintNanos = now
        pending.set(false)
        repaint()
    }

    fun dispose() {
        if (disposed.getAndSet(true)) return
        dispatch {
            cancelDelay?.invoke()
            cancelDelay = null
            pending.set(false)
        }
    }
}
