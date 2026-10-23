package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test

class SettledRequestTest {
    private class Fixture {
        data class Delayed(val due: Long, val action: () -> Unit, var cancelled: Boolean = false)
        var now = 0L
        val delayed = mutableListOf<Delayed>()
        val requests = mutableListOf<Long>()
        val settled = SettledRequest(
            scheduleDelay = { delay, action ->
                val task = Delayed(now + delay * 1_000_000, action)
                delayed.add(task)
                val cancel: () -> Unit = { task.cancelled = true }
                cancel
            },
            request = { requests.add(now / 1_000_000) },
            nanoTime = { now },
        )
        fun advanceMillis(millis: Long) {
            val target = now + millis * 1_000_000
            while (true) {
                val next = delayed.filter { !it.cancelled && it.due <= target }.minByOrNull { it.due } ?: break
                delayed.remove(next)
                now = next.due
                next.action()
            }
            now = target
        }
        fun pendingTimers() = delayed.count { !it.cancelled }
    }

    @Test
    fun `a burst of motion requests once after it pauses`() {
        val f = Fixture()
        repeat(10_000) { f.settled.activity() }
        assertEquals(1, f.pendingTimers(), "a burst arms one timer, not one per event")
        f.advanceMillis(149)
        assertTrue(f.requests.isEmpty())
        f.advanceMillis(1)
        assertEquals(listOf(150L), f.requests)
        assertEquals(0, f.pendingTimers())
        f.advanceMillis(5000)
        assertEquals(1, f.requests.size, "a settled request must not repeat by itself")
    }

    @Test
    fun `motion that keeps going requests once a second`() {
        val f = Fixture()
        repeat(300) {
            f.settled.activity()
            f.advanceMillis(10)
        }
        assertEquals(listOf(1000L, 2000L, 3000L), f.requests)
        f.advanceMillis(1000)
        assertEquals(3, f.requests.size)
    }

    @Test
    fun `motion that pauses briefly waits for the full pause`() {
        val f = Fixture()
        f.settled.activity()
        f.advanceMillis(100)
        f.settled.activity()
        f.advanceMillis(100)
        assertTrue(f.requests.isEmpty(), "the pause is counted from the last motion")
        f.advanceMillis(50)
        assertEquals(listOf(250L), f.requests)
    }

    @Test
    fun `dispose cancels the pending request and ignores later motion`() {
        val f = Fixture()
        f.settled.activity()
        f.settled.dispose()
        assertEquals(0, f.pendingTimers())
        f.settled.activity()
        f.advanceMillis(5000)
        assertTrue(f.requests.isEmpty())
        f.settled.dispose()
    }
}
