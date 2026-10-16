package com.birkankader.aibridge.toolwindow.realization

/**
 * Owns one panel's callback while its browser is acquired, moved, or released.
 * Lifecycle changes and delivered callbacks run on the UI thread. Native events
 * may arrive on another thread; ownership is checked again after dispatch.
 */
class CallbackStaging<T>(
    private val dispatch: (() -> Unit) -> Unit = { it() },
    private val isActive: () -> Boolean = { true },
) {
    private class Target<T>(val get: () -> ((T) -> Unit)?, val set: (((T) -> Unit)?) -> Unit)

    @Volatile
    private var staged: ((T) -> Unit)? = null

    @Volatile
    private var target: Target<T>? = null

    @Volatile
    private var released = false

    fun stage(callback: ((T) -> Unit)?) {
        if (released) return
        val previous = staged
        val wrapped = callback?.let {
            lateinit var guarded: (T) -> Unit
            guarded = { value ->
                if (isCurrent(guarded)) {
                    dispatch {
                        if (isCurrent(guarded)) it(value)
                    }
                }
            }
            guarded
        }
        staged = wrapped
        // A late setter on the old panel must not replace the new owner's callback.
        target?.let { binding ->
            if (binding.get() === previous) binding.set(wrapped)
        }
    }

    fun current(): ((T) -> Unit)? = staged

    /** Acquiring a pooled holder transfers its callback to this panel. */
    fun flush(get: () -> ((T) -> Unit)?, set: (((T) -> Unit)?) -> Unit): Boolean {
        if (released) return false
        target = Target(get, set)
        if (get() === staged) return false
        set(staged)
        return true
    }

    /** Invalidate queued events and detach only the callback this panel still owns. */
    fun release() {
        if (released) return
        released = true
        val previous = staged
        staged = null
        val binding = target
        target = null
        if (previous != null && binding?.get?.invoke() === previous) binding.set(null)
    }

    private fun isCurrent(callback: (T) -> Unit): Boolean =
        !released && isActive() && staged === callback && target?.get?.invoke() === callback
}
