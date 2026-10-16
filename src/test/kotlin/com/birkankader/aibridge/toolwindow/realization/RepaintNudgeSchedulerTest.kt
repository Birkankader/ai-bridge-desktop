package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.util.concurrent.ConcurrentLinkedQueue

class RepaintNudgeSchedulerTest {
    private class Fixture {
        data class Delayed(val due: Long, val action: () -> Unit, var cancelled: Boolean = false)
        var now = 0L
        val immediate = ConcurrentLinkedQueue<() -> Unit>()
        val delayed = mutableListOf<Delayed>()
        val paints = mutableListOf<Long>()
        val paintThreads = mutableListOf<Thread>()
        var onPaint: (() -> Unit)? = null
        val scheduler = RepaintNudgeScheduler(
            dispatch = { immediate.add(it) },
            scheduleDelay = { delay, action ->
                val task = Delayed(now + delay * 1_000_000, action)
                delayed.add(task)
                val cancel: () -> Unit = { task.cancelled = true }
                cancel
            },
            repaint = { paints.add(now); paintThreads.add(Thread.currentThread()); onPaint?.invoke() },
            nanoTime = { now },
        )
        fun drainEdt() {
            while (true) (immediate.poll() ?: break).invoke()
        }
        fun advanceMillis(millis: Long) {
            now += millis * 1_000_000
            val ready = delayed.filter { !it.cancelled && it.due <= now }
            delayed.removeAll(ready.toSet())
            ready.forEach { it.action() }
        }
        fun pendingTimers() = delayed.count { !it.cancelled }
    }

    @Test
    fun `ten thousand concurrent callback requests enqueue once and never repaint inline`() {
        val f = Fixture()
        val workers = (1..10).map { Thread { repeat(1000) { f.scheduler.request() } }.apply { start() } }
        workers.forEach { it.join(5000); assertFalse(it.isAlive) }
        assertTrue(f.paints.isEmpty(), "callback threads must never touch browser or Swing")
        assertEquals(1, f.immediate.size)
        f.drainEdt()
        assertEquals(listOf(0L), f.paints)
        assertEquals(listOf(Thread.currentThread()), f.paintThreads)
        assertEquals(0, f.pendingTimers())
    }

    @Test
    fun `page mouse and backup bursts share one delayed trailing repaint`() {
        val f = Fixture()
        f.scheduler.request()
        f.drainEdt()
        f.advanceMillis(1)
        repeat(10_000) { f.scheduler.request() }
        f.drainEdt()
        assertEquals(1, f.pendingTimers())
        repeat(10_000) { f.scheduler.request() }
        assertEquals(0, f.immediate.size)
        f.advanceMillis(248)
        assertEquals(1, f.paints.size)
        f.advanceMillis(1)
        assertEquals(listOf(0L, 250_000_000L), f.paints)
        assertEquals(0, f.pendingTimers())
        f.advanceMillis(1000)
        assertEquals(2, f.paints.size, "a repaint must not schedule itself indefinitely")
    }

    @Test
    fun `continuous requests repaint at most four times in one second`() {
        val f = Fixture()
        repeat(1000) {
            f.scheduler.request()
            f.drainEdt()
            if (it < 999) f.advanceMillis(1)
        }
        assertEquals(listOf(0L, 250_000_000L, 500_000_000L, 750_000_000L), f.paints)
        assertEquals(1, f.pendingTimers(), "last request must retain a trailing repaint")
        f.advanceMillis(1)
        assertEquals(1_000_000_000L, f.paints.last())
    }

    @Test
    fun `request from a repaint callback is deferred and limited`() {
        val f = Fixture()
        f.onPaint = { if (f.paints.size == 1) repeat(100) { f.scheduler.request() } }
        f.scheduler.request()
        f.drainEdt()
        assertEquals(1, f.paints.size)
        assertEquals(1, f.pendingTimers())
        f.advanceMillis(250)
        assertEquals(2, f.paints.size)
    }

    @Test
    fun `dispose before queued callback prevents repaint and future work`() {
        val f = Fixture()
        f.scheduler.request()
        f.scheduler.dispose()
        f.drainEdt()
        repeat(1000) { f.scheduler.request() }
        f.scheduler.dispose()
        assertTrue(f.paints.isEmpty())
        assertTrue(f.immediate.isEmpty())
        assertEquals(0, f.pendingTimers())
    }

    @Test
    fun `dispose cancels an already scheduled trailing repaint`() {
        val f = Fixture()
        f.scheduler.request()
        f.drainEdt()
        f.scheduler.request()
        f.drainEdt()
        assertEquals(1, f.pendingTimers())
        f.scheduler.dispose()
        f.drainEdt()
        assertEquals(0, f.pendingTimers())
        f.advanceMillis(1000)
        assertEquals(1, f.paints.size)
    }

    @Test
    fun `early timer delivery still obeys minimum interval`() {
        val f = Fixture()
        f.scheduler.request()
        f.drainEdt()
        f.scheduler.request()
        f.drainEdt()
        val early = f.delayed.removeAt(0)
        f.advanceMillis(249)
        early.action()
        assertEquals(1, f.paints.size)
        assertEquals(1, f.pendingTimers())
        f.advanceMillis(1)
        assertEquals(2, f.paints.size)
    }
}
