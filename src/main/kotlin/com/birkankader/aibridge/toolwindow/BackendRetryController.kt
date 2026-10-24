package com.birkankader.aibridge.toolwindow

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Scheduling boundary for the error panel's manual Retry action, and for the panel's
 * automatic recovery (shown again, backend back up), which goes through the same path so
 * the two never run at once.
 */
internal class BackendRetryController(private val scope: CoroutineScope) {
    private var running: Job? = null

    /** True while an accepted retry is restarting the backend or waiting for it. */
    val isRunning: Boolean
        @Synchronized get() = running != null

    /** Called on the EDT; only the accepted UI reset runs on the caller's thread. */
    @Synchronized
    fun start(
        isDisposed: () -> Boolean,
        onAccepted: () -> Unit,
        restart: () -> Unit,
        awaitReady: suspend () -> Unit,
        // Suspending, so the failure can be put on screen before the retry counts as finished.
        onFailure: suspend (Exception) -> Unit = {},
    ): Boolean {
        if (isDisposed() || !scope.isActive || running != null) return false
        val job = scope.launch(start = CoroutineStart.LAZY) {
            try {
                withContext(Dispatchers.IO) {
                    ensureActive()
                    if (!isDisposed()) restart()
                }
                if (!isDisposed()) awaitReady()
            } catch (ex: CancellationException) {
                throw ex
            } catch (ex: Exception) {
                if (!isDisposed()) onFailure(ex)
            }
        }
        running = job
        job.invokeOnCompletion {
            synchronized(this) { if (running === job) running = null }
        }
        if (isDisposed() || !scope.isActive) {
            job.cancel()
            return false
        }
        try {
            onAccepted()
            job.start()
        } catch (ex: Throwable) {
            job.cancel()
            throw ex
        }
        return true
    }
}
