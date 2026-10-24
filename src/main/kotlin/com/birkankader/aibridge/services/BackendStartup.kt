package com.birkankader.aibridge.services

import com.birkankader.aibridge.bridge.NodeProcessManager
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withTimeoutOrNull

/**
 * One spawn of a project root's backend, as the code waiting for it sees it.
 *
 * Every (re)spawn gets a new object with the next [generation], its own [port] and its own
 * single-use [pairCode]. Keeping the three together means a waiter always loads the page with
 * the pairing code of the backend that actually reported the port, and a late result from a
 * superseded spawn can only ever settle that spawn's own deferred, never the current one's.
 */
internal class BackendSpawn(val generation: Long, val pairCode: String) {
    val port = CompletableDeferred<Int>()
}

/** Result of waiting for a backend's port. */
internal sealed interface PortWait {
    data class Ready(val port: Int, val generation: Long, val pairCode: String) : PortWait

    /** [generation] did not report a port within the per-spawn budget. */
    data class TimedOut(val generation: Long) : PortWait
}

/** Cancellation message used when a spawn is superseded by a restart. */
internal const val BACKEND_RESTARTING = "Backend restarting"

/**
 * How many restarts one waiter follows before it gives up. A backend that keeps asking to be
 * restarted (exit 75) before it ever binds would otherwise keep a panel waiting forever.
 */
internal const val MAX_RESTARTS_FOLLOWED = 5

/**
 * Wait for the port of the [current] spawn, following restarts.
 *
 * A restart replaces the spawn and cancels the old one's port with [BACKEND_RESTARTING]. Before
 * this, every waiter treated that cancellation as its own and stopped silently, which left a
 * panel on "Waiting for backend to be ready..." forever whenever another panel pressed Retry or
 * the backend restarted itself. Now the waiter moves on to the new spawn, with a fresh
 * [timeoutPerSpawnMs] budget because the new spawn starts from scratch.
 *
 * The waiter's own cancellation (its panel closed) always wins, and so does disposal of the
 * service. Any other failure of the spawn is thrown to the caller.
 *
 * @param timeoutPerSpawnMs null waits without a bound.
 */
internal suspend fun awaitCurrentSpawnPort(
    timeoutPerSpawnMs: Long?,
    isDisposed: () -> Boolean,
    maxRestartsFollowed: Int = MAX_RESTARTS_FOLLOWED,
    current: () -> BackendSpawn?,
): PortWait {
    var followed = 0
    while (true) {
        val spawn = current() ?: throw IllegalStateException("No backend registered")
        val port = try {
            if (timeoutPerSpawnMs == null) spawn.port.await()
            else withTimeoutOrNull(timeoutPerSpawnMs) { spawn.port.await() }
        } catch (e: CancellationException) {
            // Our own cancellation: rethrows here and ends the wait.
            currentCoroutineContext().ensureActive()
            val next = current()
            if (isDisposed() || next == null || next === spawn) throw e
            followed += 1
            if (followed > maxRestartsFollowed) {
                throw IllegalStateException("Backend restarted $followed times before it became ready")
            }
            continue
        }
        return if (port == null) PortWait.TimedOut(spawn.generation)
        else PortWait.Ready(port, spawn.generation, spawn.pairCode)
    }
}

/**
 * Whether a spawn whose port wait timed out should be stopped.
 *
 * Only the spawn that was waited on, only while it is still starting, and never after disposal.
 * A newer generation (someone restarted meanwhile) or a backend that bound its port at the last
 * moment is left alone.
 */
internal fun shouldAbandonStalledStart(
    disposed: Boolean,
    currentGeneration: Long,
    waitedGeneration: Long,
    lifecycle: NodeProcessManager.Lifecycle?,
): Boolean =
    !disposed && currentGeneration == waitedGeneration && lifecycle == NodeProcessManager.Lifecycle.STARTING

/**
 * Whether a spawn's result (port or failure) still belongs to the live backend. A result from a
 * manager that was replaced or disposed is ignored, on the failure path as well as the success path.
 */
internal fun isCurrentSpawn(disposed: Boolean, currentManager: Any?, manager: Any): Boolean =
    !disposed && currentManager === manager

/**
 * A lazily started [Deferred] that is created again after it fails.
 *
 * Used for resource extraction, which every backend spawn waits on. A plain Deferred that failed
 * once (disk full, file locked by antivirus) stayed failed until the IDE restarted, so Retry could
 * never succeed. A Deferred that is still running or has succeeded is shared as before.
 */
internal class RetryableGate<T>(private val create: () -> Deferred<T>) {
    private var current: Deferred<T>? = null

    @Synchronized
    fun get(): Deferred<T> {
        current?.let { existing ->
            if (!(existing.isCompleted && existing.isCancelled)) return existing
        }
        return create().also { current = it }
    }
}
