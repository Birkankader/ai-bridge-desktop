package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertSame
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class CallbackStagingTest {
    private class Holder {
        var callback: ((String) -> Unit)? = null
        fun attach(panel: CallbackStaging<String>) = panel.flush({ callback }) { callback = it }
    }

    @Test
    fun `staging waits for acquisition and delivers only the latest callback`() {
        val events = mutableListOf<String>()
        val panel = CallbackStaging<String>()
        assertNull(panel.current())
        panel.stage { events += "old:$it" }
        panel.stage { events += "new:$it" }
        panel.current()?.invoke("before acquisition")
        assertTrue(events.isEmpty())
        val holder = Holder()
        assertTrue(holder.attach(panel))
        assertFalse(holder.attach(panel))
        holder.callback?.invoke("title")
        assertEquals(listOf("new:title"), events)
    }

    @Test
    fun `reused holder delivers events to the replacement panel`() {
        val events = mutableListOf<String>()
        val holder = Holder()
        val oldPanel = CallbackStaging<String>()
        oldPanel.stage { events += "old:$it" }
        holder.attach(oldPanel)
        val staleCallback = holder.callback
        val newPanel = CallbackStaging<String>()
        newPanel.stage { events += "new:$it" }
        holder.attach(newPanel)
        staleCallback?.invoke("stale")
        holder.callback?.invoke("renamed")
        assertEquals(listOf("new:renamed"), events)
    }

    @Test
    fun `closing before UI dispatch drops the queued title and detaches immediately`() {
        val queue = mutableListOf<() -> Unit>()
        val events = mutableListOf<String>()
        val panel = CallbackStaging<String>(dispatch = { queue += it })
        val holder = Holder()
        panel.stage { events += it }
        holder.attach(panel)
        val nativeCallback = holder.callback
        nativeCallback?.invoke("queued title")
        assertEquals(1, queue.size)
        assertTrue(events.isEmpty())
        panel.release()
        assertNull(holder.callback)
        assertNull(panel.current())
        queue.removeAt(0).invoke()
        nativeCallback?.invoke("after close")
        assertTrue(events.isEmpty())
        assertTrue(queue.isEmpty())
    }

    @Test
    fun `late old panel disposal preserves new owner and its queued event`() {
        val queue = mutableListOf<() -> Unit>()
        val events = mutableListOf<String>()
        val holder = Holder()
        val oldPanel = CallbackStaging<String>(dispatch = { queue += it })
        oldPanel.stage { events += "old:$it" }
        holder.attach(oldPanel)
        holder.callback?.invoke("queued before move")
        val newPanel = CallbackStaging<String>(dispatch = { queue += it })
        newPanel.stage { events += "new:$it" }
        holder.attach(newPanel)
        holder.callback?.invoke("queued after move")
        oldPanel.release()
        oldPanel.release()
        assertSame(newPanel.current(), holder.callback)
        queue.forEach { it() }
        assertEquals(listOf("new:queued after move"), events)
    }

    @Test
    fun `release then acquire during grace installs the replacement callback`() {
        val events = mutableListOf<String>()
        val holder = Holder()
        val oldPanel = CallbackStaging<String>()
        oldPanel.stage { events += "old:$it" }
        holder.attach(oldPanel)
        oldPanel.release()
        assertNull(holder.callback)
        val replacement = CallbackStaging<String>()
        replacement.stage { events += "new:$it" }
        holder.attach(replacement)
        holder.callback?.invoke("moved")
        assertEquals(listOf("new:moved"), events)
    }

    @Test
    fun `project teardown between enqueue and dispatch drops the event`() {
        val queue = mutableListOf<() -> Unit>()
        val events = mutableListOf<String>()
        var projectAlive = true
        val panel = CallbackStaging<String>(dispatch = { queue += it }, isActive = { projectAlive })
        val holder = Holder()
        panel.stage { events += it }
        holder.attach(panel)
        holder.callback?.invoke("title")
        projectAlive = false
        queue.forEach { it() }
        assertTrue(events.isEmpty())
    }

    @Test
    fun `replacing a callback drops its queued predecessor`() {
        val queue = mutableListOf<() -> Unit>()
        val events = mutableListOf<String>()
        val panel = CallbackStaging<String>(dispatch = { queue += it })
        val holder = Holder()
        panel.stage { events += "old:$it" }
        holder.attach(panel)
        holder.callback?.invoke("title")
        panel.stage { events += "new:$it" }
        holder.callback?.invoke("title")
        queue.forEach { it() }
        assertEquals(listOf("new:title"), events)
    }

    @Test
    fun `late setter from transferred panel cannot reclaim the holder`() {
        val events = mutableListOf<String>()
        val holder = Holder()
        val oldPanel = CallbackStaging<String>()
        oldPanel.stage { events += "old:$it" }
        holder.attach(oldPanel)
        val newPanel = CallbackStaging<String>()
        newPanel.stage { events += "new:$it" }
        holder.attach(newPanel)
        oldPanel.stage { events += "late:$it" }
        holder.callback?.invoke("title")
        assertEquals(listOf("new:title"), events)
    }

    @Test
    fun `closing one split leaves the other holder active`() {
        val events = mutableListOf<String>()
        val left = CallbackStaging<String>()
        val right = CallbackStaging<String>()
        left.stage { events += "left:$it" }
        right.stage { events += "right:$it" }
        val leftHolder = Holder()
        val rightHolder = Holder()
        leftHolder.attach(left)
        rightHolder.attach(right)
        left.release()
        assertNull(leftHolder.callback)
        rightHolder.callback?.invoke("title")
        assertEquals(listOf("right:title"), events)
    }

    @Test
    fun `released panel cannot stage or reacquire callbacks`() {
        val panel = CallbackStaging<String>()
        val holder = Holder()
        panel.stage { error("disposed callback invoked") }
        panel.release()
        panel.stage { error("late callback invoked") }
        assertFalse(holder.attach(panel))
        assertNull(panel.current())
        assertNull(holder.callback)
    }

    @Test
    fun `clearing callback detaches it and invalidates queued delivery`() {
        val queue = mutableListOf<() -> Unit>()
        val panel = CallbackStaging<String>(dispatch = { queue += it })
        val holder = Holder()
        panel.stage { error("cleared callback invoked") }
        holder.attach(panel)
        holder.callback?.invoke("title")
        panel.stage(null)
        assertNull(holder.callback)
        queue.forEach { it() }
    }

    @Test
    fun `acquiring without a callback removes stale previous owner`() {
        val holder = Holder()
        holder.callback = { error("stale callback invoked") }
        assertTrue(holder.attach(CallbackStaging()))
        assertNull(holder.callback)
    }
}
