package com.birkankader.aibridge.bridge

import com.birkankader.aibridge.toolwindow.realization.LoadingPhase
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.CompletableFuture
import java.time.Duration
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream

class NodeProcessManagerLifecycleTest {
    private class ProcessFixture(private val exitsOnDestroy: Boolean = true) : Process() {
        var alive = true
        var destroyed = 0
        var forced = 0
        var graceMs = 0L
        var onWait: (() -> Boolean)? = null
        override fun getOutputStream() = ByteArrayOutputStream()
        override fun getInputStream() = ByteArrayInputStream(byteArrayOf())
        override fun getErrorStream() = ByteArrayInputStream(byteArrayOf())
        override fun waitFor() = 0
        override fun waitFor(timeout: Long, unit: TimeUnit): Boolean {
            graceMs = unit.toMillis(timeout)
            return onWait?.invoke() ?: !alive
        }
        override fun exitValue() = if (alive) throw IllegalThreadStateException() else 0
        override fun isAlive() = alive
        override fun destroy() { destroyed++; if (exitsOnDestroy) alive = false }
        override fun destroyForcibly(): Process { forced++; alive = false; return this }
    }

    @Test
    fun `authenticated shutdown is sent before termination and a clean backend exit is not killed`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        var treeKills = 0
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { treeKills++; false })
        val process = ProcessFixture()
        val order = mutableListOf<String>()
        process.onWait = {
            assertEquals(listOf("request"), order)
            assertEquals(0, process.destroyed)
            order += "exit"
            process.alive = false
            true
        }
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow {
                assertTrue(mgr.isDead, "restart must be stood down before the request")
                assertEquals(0, process.destroyed)
                order += "request"
                CompletableFuture.completedFuture(Unit)
            }
            assertEquals(listOf("request", "exit"), order)
            assertEquals(0, process.destroyed)
            assertEquals(0, process.forced)
            assertEquals(0, treeKills)
            assertTrue(process.graceMs in 1..3500)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `emergency tree kill precedes parent destruction and runs once on timeout`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val process = ProcessFixture(exitsOnDestroy = false)
        var treeKills = 0
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { owned ->
            assertSame(process, owned)
            assertEquals(0, process.destroyed, "taskkill must see the live parent tree")
            assertTrue(owned.isAlive)
            treeKills++
            false // bounded helper timed out
        })
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow { CompletableFuture.failedFuture<Unit>(IllegalStateException("closed RPC")) }
            mgr.killNow()
            assertEquals(1, treeKills)
            assertEquals(1, process.destroyed)
            assertEquals(1, process.forced)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `successful emergency tree kill needs no direct parent kill`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val process = ProcessFixture()
        val unrelated = ProcessFixture()
        var treeKills = 0
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { owned ->
            assertSame(process, owned)
            treeKills++
            process.alive = false
            true
        })
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow { null }
            assertEquals(1, treeKills)
            assertEquals(0, process.destroyed)
            assertEquals(0, process.forced)
            assertTrue(unrelated.isAlive)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `failed emergency helper does not prevent direct fallback`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val process = ProcessFixture()
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { throw IllegalStateException("helper unavailable") })
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow { null }
            assertEquals(1, process.destroyed)
            assertEquals(0, process.forced)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `stalled shutdown frame shares a bounded deadline with forced termination`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { false })
        val process = ProcessFixture(exitsOnDestroy = false)
        val pendingFrame = CompletableFuture<Unit>()
        try {
            assertTrue(mgr.adoptProcess(process))
            assertTimeoutPreemptively(Duration.ofSeconds(6)) {
                mgr.killNow {
                    assertEquals(0, process.destroyed)
                    pendingFrame
                }
            }
            assertEquals(1, process.destroyed)
            assertEquals(1, process.forced)
            assertEquals(0L, process.graceMs, "flush timeout must not start another grace window")
            assertTrue(mgr.isDead)
        } finally { pendingFrame.cancel(true); mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `failed shutdown request still terminates only the owned process`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { false })
        val process = ProcessFixture()
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow { CompletableFuture.failedFuture<Unit>(IllegalStateException("closed RPC")) }
            assertEquals(1, process.destroyed)
            assertEquals(0, process.forced)
            assertTrue(process.graceMs in 0..3500)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `disposal cancels a pending startup without cancelling the shared resource gate`() {
        val parent = SupervisorJob()
        val testScope = CoroutineScope(parent + Dispatchers.Default)
        val resources = CompletableDeferred<ExtractedResources>()
        val preparing = CountDownLatch(1)
        val mgr = NodeProcessManager(testScope, wslDistro = "test-only", resourcesReady = resources,
            onProgress = { if (it == LoadingPhase.PREPARING_BACKEND) preparing.countDown() })
        try {
            mgr.start()
            assertTrue(preparing.await(5, TimeUnit.SECONDS))
            val stopped = CountDownLatch(1)
            parent.children.single().invokeOnCompletion { stopped.countDown() }
            mgr.dispose()
            assertTrue(stopped.await(5, TimeUnit.SECONDS), "manager-owned startup must finish on disposal")
            assertTrue(mgr.port.isCancelled)
            assertTrue(mgr.isDead)
            assertTrue(parent.isActive)
            assertTrue(resources.isActive, "other managers may still need the shared extraction")
        } finally { mgr.dispose(); testScope.cancel(); resources.cancel() }
    }

    @Test
    fun `late spawn completion is reaped after disposal with a bounded force fallback`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val mgr = NodeProcessManager(scope, emergencyTreeKill = { false })
        try {
            mgr.dispose()
            val late = ProcessFixture(exitsOnDestroy = false)
            assertFalse(mgr.adoptProcess(late))
            assertEquals(1, late.destroyed)
            assertEquals(1, late.forced)
            assertEquals(1500L, late.graceMs)
            assertFalse(mgr.isAlive)
            assertTrue(mgr.isDead)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `kill owns an accepted process exactly once and later start is ignored`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        var progress = 0
        val mgr = NodeProcessManager(scope, onProgress = { progress++ }, emergencyTreeKill = { false })
        val process = ProcessFixture()
        try {
            assertTrue(mgr.adoptProcess(process))
            mgr.killNow()
            mgr.start()
            mgr.dispose()
            assertEquals(1, process.destroyed)
            assertEquals(0, process.forced)
            assertEquals(0, progress)
            assertTrue(mgr.isDead)
        } finally { mgr.dispose(); scope.cancel() }
    }

    @Test
    fun `freshly created manager is not dead and not alive (STARTING)`() {
        val mgr = NodeProcessManager(CoroutineScope(Dispatchers.Default))
        // The key invariant behind the duplicate-spawn fix: a manager that exists but
        // hasn't finished starting must NOT look dead. ensureStarted only restarts when
        // isDead == true, so this prevents a concurrent second panel from racing a spawn.
        assertFalse(mgr.isDead, "a freshly created (still STARTING) manager must not report dead")
        assertFalse(mgr.isAlive, "no OS process has been spawned yet")
    }

    @Test
    fun `dispose transitions manager to dead`() {
        val mgr = NodeProcessManager(CoroutineScope(Dispatchers.Default))
        mgr.dispose()
        assertTrue(mgr.isDead, "after dispose the manager is dead")
        assertFalse(mgr.isAlive)
    }

    @Test
    fun `start emits LOCATING_NODE as its first progress phase`() {
        // start() emits LOCATING_NODE before any blocking discovery work, so it fires
        // regardless of whether node is actually installed — this is the signal the panel
        // uses to replace the frozen "Starting backend..." line. See issue #97.
        val latch = CountDownLatch(1)
        var firstPhase: LoadingPhase? = null
        val testScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val mgr = NodeProcessManager(
            testScope,
            // Skip the real host's Node/settings lookup and park on a test-owned
            // resource gate. The test needs only the first progress signal and
            // must not leak background work into uninitialized IDE services.
            wslDistro = "test-only-distro",
            resourcesReady = CompletableDeferred(),
            onProgress = { phase ->
                if (firstPhase == null) {
                    firstPhase = phase
                    latch.countDown()
                }
            },
        )
        try {
            mgr.start()
            assertTrue(latch.await(5, TimeUnit.SECONDS), "start() must emit a progress phase")
            assertEquals(LoadingPhase.LOCATING_NODE, firstPhase)
        } finally {
            testScope.cancel()
            mgr.dispose()
        }
    }

    @Test
    fun `recentStderr is null before any backend output`() {
        // The watchdog diagnostics buffer starts empty; recentStderr() must report
        // null (not an empty string) so callers can branch on "no diagnostics". #97.
        val mgr = NodeProcessManager(CoroutineScope(Dispatchers.Default))
        assertNull(mgr.recentStderr(), "no stderr should be collected before start")
        mgr.dispose()
    }

    // ─── Unified restart signal (exit code 75) ──────────────────────────

    @Test
    fun `restart exit code constant matches the backend contract`() {
        // The backend signals "respawn me on the same port" with this exact code
        // (backend/src/config/environment.ts: RESTART_EXIT_CODE = 75). If they drift,
        // the IDE side silently stops respawning on the backend's restart request.
        assertEquals(75, NodeProcessManager.RESTART_EXIT_CODE)
    }

    @Test
    fun `shouldRequestRestart is true only for code 75 on a non-dispose exit`() {
        // The unified restart rule: respawn iff the backend exited with RESTART_EXIT_CODE
        // AND the exit was not an intentional dispose. This is the whole gating policy
        // behind onRestartRequested, kept pure so it is verified without spawning Node.
        assertTrue(
            NodeProcessManager.shouldRequestRestart(75, disposed = false),
            "exit 75 from a live backend must request a restart",
        )
    }

    @Test
    fun `shouldRequestRestart is false when the exit was caused by dispose`() {
        // dispose() destroys the process and sets lifecycle = DEAD up front, so the exit
        // must be suppressed even if the code happened to be 75 — we are killing it on
        // purpose, not honouring a restart request.
        assertFalse(
            NodeProcessManager.shouldRequestRestart(75, disposed = true),
            "a dispose-driven exit must never trigger a respawn",
        )
    }

    @Test
    fun `shouldRequestRestart is false for ordinary exit codes`() {
        // A normal/graceful exit (0) or a SIGTERM exit (128+15 = 143, what destroy()
        // typically yields) is not the restart signal and must not respawn.
        assertFalse(NodeProcessManager.shouldRequestRestart(0, disposed = false))
        assertFalse(NodeProcessManager.shouldRequestRestart(143, disposed = false))
        assertFalse(NodeProcessManager.shouldRequestRestart(1, disposed = false))
    }

    @Test
    fun `isIntentionalExit is true only for a clean self-exit`() {
        // Exit 0 with no dispose = the backend retired on its own (idle shutdown).
        // Only this case stands the RPC reconnect/restart watchdog down — treating
        // it as a crash respawned the backend ~15 s after every idle shutdown,
        // forever (the D2 manual-pass restart loop).
        assertTrue(
            NodeProcessManager.isIntentionalExit(0, disposed = false),
            "a clean self-exit must stand the RPC watchdog down",
        )
    }

    @Test
    fun `isIntentionalExit is false for dispose-driven and crash exits`() {
        // dispose() kills on purpose (and typically yields 143, but even a 0 with the
        // flag set is ours); any non-zero code is a crash and must keep the
        // reconnect→restart recovery path intact.
        assertFalse(NodeProcessManager.isIntentionalExit(0, disposed = true))
        assertFalse(NodeProcessManager.isIntentionalExit(143, disposed = false))
        assertFalse(NodeProcessManager.isIntentionalExit(137, disposed = false))
        assertFalse(NodeProcessManager.isIntentionalExit(75, disposed = false))
        assertFalse(NodeProcessManager.isIntentionalExit(1, disposed = false))
    }
}
