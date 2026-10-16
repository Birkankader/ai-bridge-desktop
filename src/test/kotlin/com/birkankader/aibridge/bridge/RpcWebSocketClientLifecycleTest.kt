package com.birkankader.aibridge.bridge

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.buildJsonObject
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.net.http.WebSocket
import java.nio.ByteBuffer
import java.util.concurrent.CompletableFuture
import kotlin.coroutines.CoroutineContext

class RpcWebSocketClientLifecycleTest {
    private class QueueDispatcher : CoroutineDispatcher() {
        val work = ArrayDeque<Runnable>()
        override fun dispatch(context: CoroutineContext, block: Runnable) { work.add(block) }
        fun drain() { while (work.isNotEmpty()) work.removeFirst().run() }
    }

    private class Socket : WebSocket {
        var aborts = 0
        var requests = 0L
        var sends = 0
        var sendCompletion: CompletableFuture<WebSocket>? = null
        override fun abort() { aborts++ }
        override fun request(n: Long) { requests += n }
        override fun isInputClosed() = aborts > 0
        override fun isOutputClosed() = aborts > 0
        override fun getSubprotocol() = ""
        override fun sendText(data: CharSequence, last: Boolean): CompletableFuture<WebSocket> {
            sends++
            return sendCompletion ?: CompletableFuture.completedFuture(this)
        }
        override fun sendBinary(data: ByteBuffer, last: Boolean) = CompletableFuture.completedFuture<WebSocket>(this)
        override fun sendPing(message: ByteBuffer) = CompletableFuture.completedFuture<WebSocket>(this)
        override fun sendPong(message: ByteBuffer) = CompletableFuture.completedFuture<WebSocket>(this)
        override fun sendClose(statusCode: Int, reason: String) = CompletableFuture.completedFuture<WebSocket>(this)
    }

    @Test
    fun `shutdown notification exposes actual frame completion before socket disposal`() = Fixture().use { f ->
        f.client.connect(12345)
        val socket = Socket()
        val sent = CompletableFuture<WebSocket>()
        socket.sendCompletion = sent
        f.attempts.single().complete(socket)
        val completion = f.client.sendNotificationFlushed("SHUTDOWN_BACKEND", buildJsonObject {})
        assertSame(sent, completion)
        assertFalse(completion!!.isDone)
        assertEquals(0, socket.aborts)
        sent.complete(socket)
        assertTrue(completion.isDone)
        f.client.dispose()
        assertEquals(1, socket.aborts)
        assertNull(f.client.sendNotificationFlushed("SHUTDOWN_BACKEND", buildJsonObject {}))
    }

    private class Fixture : AutoCloseable {
        val dispatcher = QueueDispatcher()
        val scope = CoroutineScope(SupervisorJob() + dispatcher)
        val attempts = mutableListOf<CompletableFuture<WebSocket>>()
        val listeners = mutableListOf<WebSocket.Listener>()
        var connected = 0
        var restarted = 0
        val client = RpcWebSocketClient(scope, NoopRpcHandler,
            onConnected = { connected++ }, onPersistentFailure = { restarted++ },
            openWebSocket = { _, listener ->
                listeners += listener
                // A transport may finish even when cancellation was requested.
                object : CompletableFuture<WebSocket>() {
                    override fun cancel(mayInterruptIfRunning: Boolean) = false
                }.also { attempts += it }
            })
        fun fail() {
            client.connect(12345)
            attempts.last().completeExceptionally(IllegalStateException("fixture connection failure"))
        }
        override fun close() { client.dispose(); scope.cancel(); dispatcher.drain() }
    }

    @Test
    fun `late successful handshake after disposal is aborted and never connected`() = Fixture().use { f ->
        f.client.connect(12345)
        f.client.dispose()
        val socket = Socket()
        f.listeners.single().onOpen(socket)
        f.attempts.single().complete(socket)
        f.client.sendNotification("FIXTURE", buildJsonObject {})
        f.dispatcher.drain()
        assertTrue(socket.aborts > 0)
        assertEquals(0L, socket.requests)
        assertEquals(0, socket.sends)
        assertEquals(0, f.connected)
        assertEquals(0, f.restarted)
    }

    @Test
    fun `fifth handshake failure after disposal cannot restart the backend`() = Fixture().use { f ->
        repeat(4) { f.fail() }
        f.client.connect(12345)
        f.client.dispose()
        f.attempts.last().completeExceptionally(IllegalStateException("late failure"))
        f.dispatcher.drain()
        assertEquals(0, f.restarted)
        assertEquals(5, f.attempts.size)
    }

    @Test
    fun `restart queued before disposal is cancelled before execution`() = Fixture().use { f ->
        repeat(5) { f.fail() }
        f.client.dispose()
        f.dispatcher.drain()
        assertEquals(0, f.restarted)
    }

    @Test
    fun `live client still requests recovery after five failures`() = Fixture().use { f ->
        repeat(5) { f.fail() }
        f.dispatcher.drain()
        assertEquals(1, f.restarted)
    }

    @Test
    fun `superseded handshake cannot replace or disconnect the current socket`() = Fixture().use { f ->
        f.client.connect(12345)
        f.client.connect(12345)
        val current = Socket()
        f.attempts[1].complete(current)
        val stale = Socket()
        f.attempts[0].complete(stale)
        f.listeners[0].onClose(stale, 1000, "old socket")
        f.listeners[0].onError(stale, IllegalStateException("old socket"))
        f.client.sendNotification("FIXTURE", buildJsonObject {})
        assertEquals(1, stale.aborts)
        assertEquals(1, current.sends)
        assertEquals(1, f.connected)
        f.client.dispose()
        assertEquals(1, current.aborts)
    }
}
