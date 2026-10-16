package com.birkankader.aibridge.editor

import com.intellij.openapi.Disposable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** One active delivery and one replaceable pending payload, both owned by the project. */
internal class SelectionDeliveryQueue(
    parentScope: CoroutineScope,
    private val awaitPort: suspend () -> Int,
    private val canDeliver: suspend () -> Boolean,
    private val deliver: suspend (Int, String) -> Boolean,
    private val readyTimeoutMillis: Long = 30_000,
    private val onFailure: (Exception) -> Unit = {},
) : Disposable {
    private data class Selection(val payload: String, val generation: Long)
    private val lock = Any()
    private val scope = CoroutineScope(parentScope.coroutineContext + SupervisorJob(parentScope.coroutineContext[Job]))
    private val pending = Channel<Selection>(Channel.CONFLATED)
    private var closed = false
    private var generation = 0L
    private var lastDelivered: String? = null

    init {
        scope.launch {
            for (first in pending) {
                try {
                    val port = withTimeoutOrNull(readyTimeoutMillis) { awaitPort() } ?: continue
                    // Backend startup can be slow. Only the newest selection still matters
                    // once it is ready; stale text must not be replayed in a burst.
                    var selection = first
                    while (true) selection = pending.tryReceive().getOrNull() ?: break
                    if (!canDeliver()) continue
                    ensureActive()
                    val shouldSend = synchronized(lock) {
                        !closed && selection.generation == generation && selection.payload != lastDelivered
                    }
                    if (!shouldSend) continue
                    if (deliver(port, selection.payload)) {
                        synchronized(lock) {
                            if (!closed && selection.generation == generation) lastDelivered = selection.payload
                        }
                    }
                } catch (ex: CancellationException) {
                    throw ex
                } catch (ex: Exception) {
                    onFailure(ex)
                }
            }
        }
    }

    fun submit(payload: String): Boolean = synchronized(lock) {
        if (closed || !scope.isActive) false else pending.trySend(Selection(payload, generation)).isSuccess
    }

    fun clearDedupCache() = synchronized(lock) {
        generation++
        lastDelivered = null
    }

    override fun dispose() {
        synchronized(lock) {
            if (closed) return
            closed = true
            lastDelivered = null
            pending.cancel()
        }
        scope.cancel()
    }
}
