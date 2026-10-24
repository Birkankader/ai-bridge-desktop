package com.birkankader.aibridge.toolwindow

import com.birkankader.aibridge.bridge.NodeProcessManager.Lifecycle

/**
 * What a chat panel's startup looks like at one moment, read on the EDT.
 *
 * @property realized the browser was acquired, i.e. the indexing wait is over. Before that the
 *   panel is deliberately waiting and there is nothing to recover.
 * @property pageLoaded the page was loaded into the browser at least once.
 * @property showingError the "backend failed to start" panel is on screen.
 * @property startupInProgress a port wait, Retry, reboot or recovery is running for this panel.
 * @property lifecycle the project root's backend, null when no process is managed.
 * @property pageOnStalePort the page was loaded from a port the running backend no longer uses.
 */
internal data class ChatPanelStartupState(
    val realized: Boolean,
    val pageLoaded: Boolean,
    val showingError: Boolean,
    val startupInProgress: Boolean,
    val lifecycle: Lifecycle?,
    val pageOnStalePort: Boolean,
)

/**
 * When a chat panel restarts or reloads on its own. Kept free of Swing and JCEF so the
 * decisions can be tested directly.
 *
 * The rule throughout: a healthy panel is never touched — no reload, no restart.
 */
internal object BackendRecoveryPolicy {

    /**
     * The panel became visible again (tool window shown, tab selected). Closing and reopening
     * is what users do when a panel is stuck, so recover when it is stuck:
     *  - the error panel is up,
     *  - the loading label is up but nothing is waiting any more,
     *  - the page is loaded but its backend is gone, still starting with nobody waiting on it,
     *    or running on another port.
     */
    fun shouldRecoverOnReshow(state: ChatPanelStartupState): Boolean = when {
        !state.realized || state.startupInProgress -> false
        state.showingError -> true
        !state.pageLoaded -> true
        else -> when (state.lifecycle) {
            null, Lifecycle.DEAD, Lifecycle.STARTING -> true
            Lifecycle.RUNNING -> state.pageOnStalePort
        }
    }

    /**
     * The project's backend changed state. Only a RUNNING backend can fix anything: the
     * error panel or a stranded loading label can now load the page, and a page left on an
     * old port can be reloaded. A panel that is already waiting picks the change up itself.
     */
    fun shouldRecoverOnBackendRunning(state: ChatPanelStartupState): Boolean = when {
        state.lifecycle != Lifecycle.RUNNING || !state.realized || state.startupInProgress -> false
        state.showingError || !state.pageLoaded -> true
        else -> state.pageOnStalePort
    }

    /**
     * Whether a port that just became ready should be (re)loaded into the browser.
     *
     * A page already showing on the same port is left alone: it reconnects to a respawned
     * backend by itself with the stable token it holds. It is reloaded when it is pointing at
     * another port, when it is not on screen (the error panel replaced it), or — only when
     * [refreshOnNewGeneration] — when a new backend generation answered, so it is loaded with
     * that generation's fresh pairing code.
     */
    fun shouldLoadPage(
        pageLoaded: Boolean,
        browserAttached: Boolean,
        loadedPort: Int,
        loadedGeneration: Long,
        port: Int,
        generation: Long,
        refreshOnNewGeneration: Boolean,
    ): Boolean = when {
        !pageLoaded || !browserAttached -> true
        loadedPort != port -> true
        else -> refreshOnNewGeneration && loadedGeneration != generation
    }

    /** Recovering from a missing backend respawns it, so the page is refreshed against the new one. */
    fun refreshOnNewGeneration(lifecycle: Lifecycle?): Boolean =
        lifecycle == null || lifecycle == Lifecycle.DEAD
}
