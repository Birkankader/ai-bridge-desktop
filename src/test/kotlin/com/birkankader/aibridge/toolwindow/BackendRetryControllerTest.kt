package com.birkankader.aibridge.toolwindow

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.CoroutineContext
import javax.swing.SwingUtilities

class BackendRetryControllerTest {
    @Test
    fun `disposal before background dispatch prevents restarting`() {
        val scheduled = java.util.concurrent.ConcurrentLinkedQueue<Runnable>()
        val dispatcher = object : CoroutineDispatcher() {
            override fun dispatch(context: CoroutineContext, block: Runnable) { scheduled += block }
        }
        val scope = CoroutineScope(SupervisorJob() + dispatcher)
        val calls = AtomicInteger()
        val controller = BackendRetryController(scope)
        assertTrue(controller.start({ false }, {}, { calls.incrementAndGet() }, { calls.incrementAndGet() }))
        scope.cancel()
        while (true) (scheduled.poll() ?: break).run()
        assertEquals(0, calls.get())
        assertFalse(controller.start({ false }, {}, { calls.incrementAndGet() }, {}))
    }

    @Test
    fun `closing a panel during restart prevents subsequent loading work`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val completed = CountDownLatch(1)
        val loaded = AtomicInteger()
        scope.coroutineContext[Job]!!.invokeOnCompletion { completed.countDown() }
        try {
            BackendRetryController(scope).start({ false }, {}, {
                entered.countDown(); release.await(5, TimeUnit.SECONDS)
            }, { loaded.incrementAndGet() })
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            scope.cancel()
            release.countDown()
            assertTrue(completed.await(5, TimeUnit.SECONDS))
            assertEquals(0, loaded.get())
        } finally { release.countDown(); scope.cancel() }
    }

    @Test
    fun `slow restart releases EDT immediately and duplicate clicks do not restart again`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val controller = BackendRetryController(scope)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val edtFree = CountDownLatch(1)
        val finished = CountDownLatch(1)
        val secondAccepted = AtomicReference<Boolean>()
        val starts = AtomicInteger()
        val restartOnEdt = AtomicReference<Boolean>()
        try {
            SwingUtilities.invokeLater {
                controller.start({ false }, {}, {
                    starts.incrementAndGet()
                    restartOnEdt.set(SwingUtilities.isEventDispatchThread())
                    entered.countDown()
                    release.await(5, TimeUnit.SECONDS)
                }, { finished.countDown() })
                secondAccepted.set(controller.start({ false }, {}, { starts.incrementAndGet() }, {}))
                edtFree.countDown()
            }
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            assertTrue(edtFree.await(500, TimeUnit.MILLISECONDS), "Retry must not hold EDT while the old process exits")
            assertFalse(restartOnEdt.get())
            assertFalse(secondAccepted.get())
            assertEquals(1, starts.get())
            release.countDown()
            assertTrue(finished.await(5, TimeUnit.SECONDS))
        } finally {
            release.countDown()
            scope.cancel()
            SwingUtilities.invokeAndWait {}
        }
    }

    @Test
    fun `a retry counts as running until its failure has been shown`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val controller = BackendRetryController(scope)
        val failureShown = CountDownLatch(1)
        val runningWhileShowing = AtomicReference<Boolean>()
        val showFailure = CountDownLatch(1)
        try {
            assertFalse(controller.isRunning)
            assertTrue(controller.start({ false }, {}, {}, { throw IllegalStateException("no port") }, { _ ->
                // Suspends like the panel's hop to the EDT; recovery must not see a gap here.
                kotlinx.coroutines.delay(50)
                runningWhileShowing.set(controller.isRunning)
                showFailure.countDown()
                failureShown.countDown()
            }))
            assertTrue(failureShown.await(5, TimeUnit.SECONDS))
            assertTrue(runningWhileShowing.get(), "the retry must still count as running while its failure is shown")
            val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5)
            while (controller.isRunning && System.nanoTime() < deadline) Thread.sleep(10)
            assertFalse(controller.isRunning, "a finished retry must let the next one start")
            assertTrue(controller.start({ false }, {}, {}, {}))
        } finally {
            showFailure.countDown()
            scope.cancel()
        }
    }

    @Test
    fun `disposed panel rejects retry before changing UI or restarting`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val calls = AtomicInteger()
        try {
            assertFalse(BackendRetryController(scope).start({ true }, { calls.incrementAndGet() },
                { calls.incrementAndGet() }, { calls.incrementAndGet() }))
            assertEquals(0, calls.get())
        } finally { scope.cancel() }
    }
}
