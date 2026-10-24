package com.birkankader.aibridge.services

import com.birkankader.aibridge.bridge.NodeProcessManager.Lifecycle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotSame
import org.junit.jupiter.api.Assertions.assertSame
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class BackendStartupTest {

    /** Mirrors BackendInstance.start(): publish the new spawn, then cancel the old one. */
    private class Spawns {
        @Volatile var current: BackendSpawn? = BackendSpawn(1, "pair-1")
        @Volatile var disposed = false

        fun restart(): BackendSpawn {
            val previous = current!!
            val next = BackendSpawn(previous.generation + 1, "pair-${previous.generation + 1}")
            current = next
            if (!previous.port.isCompleted) previous.port.cancel(CancellationException(BACKEND_RESTARTING))
            return next
        }

        suspend fun await(timeoutMs: Long? = null, maxRestarts: Int = MAX_RESTARTS_FOLLOWED): PortWait =
            awaitCurrentSpawnPort(timeoutMs, { disposed }, maxRestarts) { current }
    }

    @Test
    fun `a waiter follows a restart to the new generation instead of stopping`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { spawns.await() }
        val second = spawns.restart()
        yield()
        assertTrue(waiter.isActive, "the restart must not end the wait")
        second.port.complete(4123)
        assertEquals(PortWait.Ready(4123, 2, "pair-2"), withTimeout(2_000) { waiter.await() })
    }

    @Test
    fun `each spawn gets its own timeout budget and the timeout names the generation waited on`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { spawns.await(timeoutMs = 600) }
        delay(400)
        spawns.restart()
        // 400 ms into the first budget; the second spawn must get a fresh 600 ms, not the 200 ms left.
        delay(400)
        assertTrue(waiter.isActive, "the new spawn starts a fresh budget")
        assertEquals(PortWait.TimedOut(2), withTimeout(2_000) { waiter.await() })
    }

    @Test
    fun `the waiter's own cancellation wins over following a restart`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { spawns.await() }
        waiter.cancelAndJoin()
        assertTrue(waiter.isCancelled)
        // The spawn itself is untouched by the waiter going away.
        assertFalse(spawns.current!!.port.isCompleted)
    }

    @Test
    fun `service disposal ends the wait instead of following`() = runBlocking {
        val spawns = Spawns()
        val first = spawns.current!!
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { runCatching { spawns.await() } }
        spawns.disposed = true
        first.port.cancel(CancellationException("Backend service disposed"))
        val result = withTimeout(2_000) { waiter.await() }
        assertTrue(result.exceptionOrNull() is CancellationException)
    }

    @Test
    fun `a cancelled spawn that was not replaced is not followed`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { runCatching { spawns.await() } }
        spawns.current!!.port.cancel(CancellationException("gone"))
        assertTrue(withTimeout(2_000) { waiter.await() }.exceptionOrNull() is CancellationException)
    }

    @Test
    fun `a start failure of the current spawn reaches the waiter`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { runCatching { spawns.await() } }
        spawns.current!!.port.completeExceptionally(IllegalStateException("Node.js executable not found"))
        val failure = withTimeout(2_000) { waiter.await() }.exceptionOrNull()
        assertTrue(failure is IllegalStateException)
        assertEquals("Node.js executable not found", failure!!.message)
    }

    @Test
    fun `a late failure of a superseded spawn cannot fail the new generation`() = runBlocking {
        val spawns = Spawns()
        val first = spawns.current!!
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { spawns.await() }
        val second = spawns.restart()
        yield()
        // The old manager reports its failure after it was replaced.
        assertFalse(first.port.completeExceptionally(IllegalStateException("old spawn died")))
        second.port.complete(5000)
        assertEquals(PortWait.Ready(5000, 2, "pair-2"), withTimeout(2_000) { waiter.await() })
    }

    @Test
    fun `a backend that keeps restarting is given up on after a bounded number of restarts`() = runBlocking {
        val spawns = Spawns()
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { runCatching { spawns.await(maxRestarts = 2) } }
        repeat(3) { spawns.restart(); yield() }
        val failure = withTimeout(2_000) { waiter.await() }.exceptionOrNull()
        assertTrue(failure is IllegalStateException, "got $failure")
    }

    @Test
    fun `a port that is already known is returned at once`() = runBlocking {
        val spawns = Spawns()
        spawns.current!!.port.complete(7777)
        assertEquals(PortWait.Ready(7777, 1, "pair-1"), spawns.await(timeoutMs = 10))
    }

    @Test
    fun `no registered backend is an error, not a hang`() {
        assertThrows(IllegalStateException::class.java) {
            runBlocking { awaitCurrentSpawnPort(100, { false }) { null } }
        }
    }

    @Test
    fun `only the spawn that was waited on is abandoned, and only while it is still starting`() {
        assertTrue(shouldAbandonStalledStart(false, currentGeneration = 3, waitedGeneration = 3, lifecycle = Lifecycle.STARTING))
        // Someone restarted meanwhile: the new spawn has its own budget.
        assertFalse(shouldAbandonStalledStart(false, currentGeneration = 4, waitedGeneration = 3, lifecycle = Lifecycle.STARTING))
        // The port arrived at the last moment.
        assertFalse(shouldAbandonStalledStart(false, currentGeneration = 3, waitedGeneration = 3, lifecycle = Lifecycle.RUNNING))
        // Already dead (or already stopped): the next ensureStarted respawns it anyway.
        assertFalse(shouldAbandonStalledStart(false, currentGeneration = 3, waitedGeneration = 3, lifecycle = Lifecycle.DEAD))
        assertFalse(shouldAbandonStalledStart(false, currentGeneration = 3, waitedGeneration = 3, lifecycle = null))
        assertFalse(shouldAbandonStalledStart(true, currentGeneration = 3, waitedGeneration = 3, lifecycle = Lifecycle.STARTING))
    }

    @Test
    fun `results of a replaced or disposed manager are ignored`() {
        val manager = Any()
        assertTrue(isCurrentSpawn(disposed = false, currentManager = manager, manager = manager))
        assertFalse(isCurrentSpawn(disposed = false, currentManager = Any(), manager = manager))
        assertFalse(isCurrentSpawn(disposed = false, currentManager = null, manager = manager))
        assertFalse(isCurrentSpawn(disposed = true, currentManager = manager, manager = manager))
    }

    @Test
    fun `a failed gate is created again while a running or successful one is shared`() = runBlocking {
        // Supervised like the service scope: a failed extraction must not cancel its siblings.
        val gateScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            var attempts = 0
            val gate = RetryableGate {
                attempts += 1
                val attempt = attempts
                gateScope.async(start = CoroutineStart.LAZY) {
                    if (attempt == 1) throw IllegalStateException("extraction failed") else "resources"
                }
            }
            val first = gate.get()
            assertSame(first, gate.get(), "an unstarted gate is shared")
            assertTrue(runCatching { first.await() }.isFailure)

            val second = gate.get()
            assertNotSame(first, second, "a failed gate is not handed out again")
            assertEquals("resources", second.await())
            assertSame(second, gate.get(), "a successful gate is shared")
            assertEquals(2, attempts)
        } finally {
            gateScope.cancel()
        }
    }

    @Test
    fun `a gate that is still running is not restarted`() = runBlocking {
        val release = CompletableDeferred<String>()
        var attempts = 0
        val gateScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val gate = RetryableGate { attempts += 1; gateScope.async { release.await() } }
            val running = gate.get()
            yield()
            assertSame(running, gate.get())
            release.complete("done")
            assertEquals("done", running.await())
        } finally {
            gateScope.cancel()
        }
        assertEquals(1, attempts)
    }
}
