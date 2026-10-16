package com.birkankader.aibridge.editor

import com.intellij.openapi.util.Disposer
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

class SelectionDeliveryQueueTest {
    @Test
    fun `selection waits are bounded and a later event can retry`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val cancelled = CountDownLatch(1)
        val sent = CountDownLatch(1)
        val waits = AtomicInteger()
        val gate = CompletableDeferred<Int>()
        val bodies = CopyOnWriteArrayList<String>()
        val queue = SelectionDeliveryQueue(scope, awaitPort = {
            if (waits.incrementAndGet() == 1) {
                try { gate.await() } finally { cancelled.countDown() }
            } else 1234
        }, canDeliver = { true }, deliver = { _, body -> bodies += body; sent.countDown(); true },
            readyTimeoutMillis = 50)
        try {
            queue.submit("expired")
            assertTrue(cancelled.await(5, TimeUnit.SECONDS))
            queue.submit("current")
            assertTrue(sent.await(5, TimeUnit.SECONDS))
            assertEquals(listOf("current"), bodies)
        } finally { queue.dispose(); scope.cancel(); gate.cancel() }
    }

    @Test
    fun `closing consumer while backend starts suppresses POST but reopening refreshes same selection`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val port = CompletableDeferred<Int>()
        var visible = true
        val bodies = mutableListOf<String>()
        val queue = SelectionDeliveryQueue(scope, { port.await() }, { visible }, { _, body -> bodies += body; true })
        try {
            queue.submit("current selection")
            visible = false
            port.complete(1234)
            assertTrue(bodies.isEmpty())
            visible = true
            queue.clearDedupCache()
            queue.submit("current selection")
            assertEquals(listOf("current selection"), bodies)
        } finally { queue.dispose(); scope.cancel() }
    }

    @Test
    fun `only successful payloads deduplicate and same line edited text is delivered`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val bodies = mutableListOf<String>()
        var success = false
        val queue = SelectionDeliveryQueue(scope, { 1234 }, { true }, { _, body -> bodies += body; success })
        try {
            val first = """{"path":"a.kt","startLine":1,"selectedText":"old"}"""
            val edited = """{"path":"a.kt","startLine":1,"selectedText":"new"}"""
            queue.submit(first)
            success = true
            queue.submit(first)
            queue.submit(first)
            queue.submit(edited)
            assertEquals(listOf(first, first, edited), bodies)
            queue.clearDedupCache()
            queue.clearDedupCache()
            queue.submit(edited)
            assertEquals(listOf(first, first, edited, edited), bodies)
        } finally { queue.dispose(); scope.cancel() }
    }

    @Test
    fun `projects keep independent dedup caches for identical selections`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val first = mutableListOf<String>()
        val second = mutableListOf<String>()
        val one = SelectionDeliveryQueue(scope, { 1234 }, { true }, { _, body -> first += body; true })
        val two = SelectionDeliveryQueue(scope, { 1235 }, { true }, { _, body -> second += body; true })
        try {
            one.submit("same selected file")
            two.submit("same selected file")
            one.submit("same selected file")
            two.submit("same selected file")
            assertEquals(listOf("same selected file"), first)
            assertEquals(first, second)
            one.dispose()
            two.submit("second project remains active")
            assertEquals(2, second.size)
        } finally { one.dispose(); two.dispose(); scope.cancel() }
    }

    @Test
    fun `slow HTTP delivery retains only latest pending payload and reset survives old completion`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val response = CompletableDeferred<Unit>()
        val bodies = mutableListOf<String>()
        val queue = SelectionDeliveryQueue(scope, { 1234 }, { true }, { _, body ->
            bodies += body
            if (bodies.size == 1) response.await()
            true
        })
        try {
            queue.submit("first")
            repeat(1000) { queue.submit("selection-$it") }
            assertEquals(listOf("first"), bodies)
            queue.clearDedupCache()
            queue.submit("first")
            response.complete(Unit)
            assertEquals(listOf("first", "first"), bodies, "pre-reload completion must not suppress the refresh")
        } finally { queue.dispose(); scope.cancel(); response.cancel() }
    }

    @Test
    fun `backend startup retains one waiter and delivers only latest selection in a burst`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val port = CompletableDeferred<Int>()
        val waiting = CountDownLatch(1)
        val sent = CountDownLatch(1)
        val waits = AtomicInteger()
        val bodies = CopyOnWriteArrayList<String>()
        val queue = SelectionDeliveryQueue(scope, awaitPort = {
            waits.incrementAndGet(); waiting.countDown(); port.await()
        }, canDeliver = { true }, deliver = { _, body -> bodies += body; sent.countDown(); true })
        try {
            queue.submit("first")
            assertTrue(waiting.await(5, TimeUnit.SECONDS))
            repeat(1000) { queue.submit("selection-$it") }
            assertEquals(1, waits.get(), "selection changes must not create waiting coroutines per event")
            port.complete(1234)
            assertTrue(sent.await(5, TimeUnit.SECONDS))
            assertEquals(listOf("selection-999"), bodies)
        } finally { queue.dispose(); scope.cancel(); port.cancel() }
    }

    @Test
    fun `project disposal cancels readiness wait and drops pending selection`() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val owner = Disposer.newDisposable()
        val port = CompletableDeferred<Int>()
        val waiting = CountDownLatch(1)
        val cancelled = CountDownLatch(1)
        val sends = AtomicInteger()
        val queue = SelectionDeliveryQueue(scope, awaitPort = {
            waiting.countDown()
            try { port.await() } finally { cancelled.countDown() }
        }, canDeliver = { true }, deliver = { _, _ -> sends.incrementAndGet(); true })
        Disposer.register(owner, queue)
        try {
            queue.submit("selected code")
            assertTrue(waiting.await(5, TimeUnit.SECONDS))
            Disposer.dispose(owner)
            assertTrue(cancelled.await(500, TimeUnit.MILLISECONDS), "disposed project must release the selection waiter")
            assertFalse(queue.submit("late selection"))
            port.complete(1234)
            assertEquals(0, sends.get())
            assertTrue(scope.coroutineContext[kotlinx.coroutines.Job]!!.isActive)
        } finally { Disposer.dispose(owner); queue.dispose(); scope.cancel(); port.cancel() }
    }
}
