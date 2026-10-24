package com.birkankader.aibridge.toolwindow

import com.birkankader.aibridge.bridge.NodeProcessManager.Lifecycle
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class BackendRecoveryPolicyTest {

    private val healthy = ChatPanelStartupState(
        realized = true,
        pageLoaded = true,
        showingError = false,
        startupInProgress = false,
        lifecycle = Lifecycle.RUNNING,
        pageOnStalePort = false,
    )

    // ─── Re-show ────────────────────────────────────────────────────

    @Test
    fun `a healthy panel does nothing when shown again`() {
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnReshow(healthy))
    }

    @Test
    fun `the error panel recovers when shown again`() {
        val failed = healthy.copy(pageLoaded = false, showingError = true, lifecycle = Lifecycle.DEAD)
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(failed))
        // Even if the backend is up again (another panel retried), the panel still has to load.
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(failed.copy(lifecycle = Lifecycle.RUNNING)))
    }

    @Test
    fun `a loading label that nobody is waiting for any more recovers`() {
        val stranded = healthy.copy(pageLoaded = false, lifecycle = Lifecycle.STARTING)
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(stranded))
    }

    @Test
    fun `a panel that is still waiting is left to its wait`() {
        val waiting = healthy.copy(pageLoaded = false, startupInProgress = true, lifecycle = Lifecycle.STARTING)
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnReshow(waiting))
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnReshow(waiting.copy(showingError = true)))
    }

    @Test
    fun `the deliberate indexing wait is not interrupted`() {
        val indexing = healthy.copy(realized = false, pageLoaded = false, lifecycle = Lifecycle.STARTING)
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnReshow(indexing))
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnReshow(indexing.copy(lifecycle = null)))
    }

    @Test
    fun `a loaded page whose backend is gone recovers`() {
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(healthy.copy(lifecycle = Lifecycle.DEAD)))
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(healthy.copy(lifecycle = null)))
    }

    @Test
    fun `a loaded page with a starting backend gets a bounded wait`() {
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(healthy.copy(lifecycle = Lifecycle.STARTING)))
    }

    @Test
    fun `a loaded page on a port the backend no longer uses is reloaded`() {
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnReshow(healthy.copy(pageOnStalePort = true)))
    }

    // ─── Backend state change ───────────────────────────────────────

    @Test
    fun `the error panel recovers once the backend is running again`() {
        val failed = healthy.copy(pageLoaded = false, showingError = true)
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(failed))
    }

    @Test
    fun `only a running backend triggers recovery from a state change`() {
        val failed = healthy.copy(pageLoaded = false, showingError = true)
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(failed.copy(lifecycle = Lifecycle.STARTING)))
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(failed.copy(lifecycle = Lifecycle.DEAD)))
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(failed.copy(lifecycle = null)))
    }

    @Test
    fun `a state change never touches a healthy or busy panel`() {
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(healthy))
        val waiting = healthy.copy(pageLoaded = false, startupInProgress = true)
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(waiting))
        val indexing = healthy.copy(realized = false, pageLoaded = false)
        assertFalse(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(indexing))
    }

    @Test
    fun `a page left on an old port is reloaded when the backend comes back elsewhere`() {
        assertTrue(BackendRecoveryPolicy.shouldRecoverOnBackendRunning(healthy.copy(pageOnStalePort = true)))
    }

    // ─── Load / reload ──────────────────────────────────────────────

    private fun shouldLoad(
        pageLoaded: Boolean = true,
        browserAttached: Boolean = true,
        loadedPort: Int = 5000,
        loadedGeneration: Long = 1,
        port: Int = 5000,
        generation: Long = 1,
        refresh: Boolean = false,
    ) = BackendRecoveryPolicy.shouldLoadPage(
        pageLoaded, browserAttached, loadedPort, loadedGeneration, port, generation, refresh,
    )

    @Test
    fun `a page that was never loaded is loaded`() {
        assertTrue(shouldLoad(pageLoaded = false, browserAttached = false, loadedPort = 0, loadedGeneration = 0))
    }

    @Test
    fun `a page showing on the same backend is not reloaded`() {
        assertFalse(shouldLoad())
        assertFalse(shouldLoad(refresh = true))
    }

    @Test
    fun `a respawn on the same port is left to the page's own reconnect unless a refresh was asked for`() {
        assertFalse(shouldLoad(generation = 2, refresh = false))
        assertTrue(shouldLoad(generation = 2, refresh = true))
    }

    @Test
    fun `a page pointing at another port is always reloaded`() {
        assertTrue(shouldLoad(port = 5001))
    }

    @Test
    fun `a page the error panel replaced is put back`() {
        assertTrue(shouldLoad(browserAttached = false))
    }

    @Test
    fun `only recovery from a missing backend refreshes against the new generation`() {
        assertTrue(BackendRecoveryPolicy.refreshOnNewGeneration(Lifecycle.DEAD))
        assertTrue(BackendRecoveryPolicy.refreshOnNewGeneration(null))
        assertFalse(BackendRecoveryPolicy.refreshOnNewGeneration(Lifecycle.STARTING))
        assertFalse(BackendRecoveryPolicy.refreshOnNewGeneration(Lifecycle.RUNNING))
    }

    // ─── Reload path ────────────────────────────────────────────────

    @Test
    fun `a reload keeps the conversation the page was showing`() {
        assertEquals(
            "/sessions/abc-123",
            reloadPathSegment("http://localhost:5123/sessions/abc-123?panelId=p&theme=dark", "/sessions/new"),
        )
        assertEquals("/session-panel", reloadPathSegment("http://127.0.0.1:5123/session-panel", "/x"))
    }

    @Test
    fun `a reload falls back when the browser is not on one of our pages`() {
        assertEquals("/sessions/new", reloadPathSegment(null, "/sessions/new"))
        assertEquals("/sessions/new", reloadPathSegment("about:blank", "/sessions/new"))
        assertEquals("/sessions/new", reloadPathSegment("chrome-error://chromewebdata/", "/sessions/new"))
        assertEquals("/sessions/new", reloadPathSegment("http://localhost:5123/", "/sessions/new"))
        assertEquals("/sessions/new", reloadPathSegment("https://example.com/sessions/x", "/sessions/new"))
        assertEquals("/sessions/new", reloadPathSegment("not a url", "/sessions/new"))
    }
}
