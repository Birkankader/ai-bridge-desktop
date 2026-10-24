package com.birkankader.aibridge.bridge

import com.birkankader.aibridge.toolwindow.redactUrlSecrets
import com.intellij.openapi.Disposable
import com.intellij.openapi.diagnostic.Logger
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import java.net.URI
import java.net.http.HttpClient
import java.net.http.WebSocket
import java.util.concurrent.CompletionStage
import java.util.concurrent.CompletableFuture

/**
 * The Sec-WebSocket-Protocol marker paired with the per-launch auth token on the
 * control channel. Mirrors the backend's AUTH_SUBPROTOCOL (ws-server.ts) and the
 * webview's AUTH_SUBPROTOCOL (webview authToken.ts) — one wire value everywhere.
 */
internal const val AUTH_SUBPROTOCOL = "ai-bridge-auth"

/**
 * WebSocket client that connects to the Node.js backend's /rpc endpoint.
 * Receives JSON-RPC requests from the backend and dispatches them to
 * the provided RpcHandler (which routes to the correct project's panel).
 *
 * This replaces the old stdout/stdin JSON-RPC communication, enabling
 * reconnection when the IDE restarts without needing to re-spawn the backend.
 */
class RpcWebSocketClient(
    private val scope: CoroutineScope,
    private val rpcHandler: NodeProcessManager.RpcHandler,
    private val onPersistentFailure: (() -> Unit)? = null,
    private val onConnected: (() -> Unit)? = null,
    /**
     * Plugin error boundary hook: invoked when handling a Node→IDE RPC call throws, so the
     * caught exception can be forwarded to the single Kotlin reporting point. The first arg
     * is the throwable, the second a short `where` tag. Kept as a callback (not a direct
     * NodeBackendService reference) to avoid a service↔client cycle and stay unit-testable.
     */
    private val onError: ((Throwable, String) -> Unit)? = null,
    /**
     * Invoked for a Node→Kotlin JSON-RPC *notification* (a message with no `id`, so no
     * response is expected). The backend uses these for one-way state pushes, e.g.
     * HOST_MODE_CHANGED carrying the current `hostMode` (issue #7). The first arg is the
     * method, the second its params. Kept as a callback (not a direct service reference)
     * so the dispatch stays unit-testable and the client has no upward dependency.
     */
    private val onNotification: ((String, JsonObject) -> Unit)? = null,
    /**
     * Stable control-channel auth token. The backend requires it on the /rpc upgrade
     * (Phase 1), carried in the Sec-WebSocket-Protocol header alongside the `ai-bridge-auth`
     * marker — the same value the node process was spawned with (AI_BRIDGE_AUTH_TOKEN) and
     * the value the JCEF webview obtains by redeeming its pairing code. NEVER logged.
     * Empty only in unit tests that don't open a real socket.
     */
    private val authToken: String = "",
    private val openWebSocket: (URI, WebSocket.Listener) -> CompletableFuture<WebSocket> = { uri, listener ->
        val builder = HttpClient.newHttpClient().newWebSocketBuilder()
        if (authToken.isNotEmpty()) builder.subprotocols(AUTH_SUBPROTOCOL, authToken)
        builder.buildAsync(uri, listener)
    },
) : Disposable {

    private val logger = Logger.getInstance(RpcWebSocketClient::class.java)
    private val json = Json { ignoreUnknownKeys = true; isLenient = true }

    private val clientScope = CoroutineScope(scope.coroutineContext + SupervisorJob(scope.coroutineContext[Job]))
    @Volatile private var webSocket: WebSocket? = null
    private var reconnectJob: Job? = null
    private var pendingConnection: CompletableFuture<WebSocket>? = null
    @Volatile private var connectionEpoch = 0L

    @Volatile
    private var disposed = false

    private var consecutiveFailures = 0
    private val MAX_FAILURES_BEFORE_RESTART = 5

    /**
     * Connect to the RPC WebSocket endpoint.
     * Automatically retries on failure with exponential backoff.
     */
    fun connect(port: Int) {
        connectInternal(port)
    }

    /**
     * Send a JSON-RPC notification (no id, no response expected) to the Node.js backend.
     * Used for IDE-originated events such as native drag-and-drop that the backend then
     * routes to the appropriate webview connection.
     */
    fun sendNotification(method: String, params: JsonObject) {
        sendNotificationFlushed(method, params)
    }

    /** Completion means the frame was sent, not that the backend handled it. */
    fun sendNotificationFlushed(method: String, params: JsonObject): CompletableFuture<WebSocket>? {
        if (disposed) return null
        val ws = webSocket
        if (ws == null) {
            logger.warn("RPC WebSocket not connected; dropping notification: $method")
            return null
        }
        val message = buildJsonObject {
            put("jsonrpc", "2.0")
            put("method", method)
            put("params", params)
        }
        val text = json.encodeToString(JsonObject.serializer(), message)
        logger.debug("[NativeDrop] sendNotification method=$method, payload length=${text.length}")
        return ws.sendText(text, true)
    }

    @Synchronized
    private fun connectInternal(port: Int) {
        if (disposed) return
        reconnectJob?.cancel()
        val epoch = ++connectionEpoch
        pendingConnection?.cancel(true)
        val uri = URI.create("ws://127.0.0.1:$port/rpc")

        logger.info("Connecting to RPC WebSocket: $uri")

        // Carry the per-launch auth token as the `ai-bridge-auth` subprotocol so the
        // backend's upgrade handler accepts the /rpc control channel. The header
        // becomes `Sec-WebSocket-Protocol: ai-bridge-auth, <token>`; the backend echoes
        // back only the `ai-bridge-auth` marker. When the token is empty (tests) we skip
        // the subprotocol entirely.
        val attempt = openWebSocket(uri, RpcWebSocketListener(port, epoch))
        pendingConnection = attempt
        attempt.whenComplete { ws, error ->
            synchronized(this) {
                // buildAsync may finish after disposal or after a replacement
                // attempt. Such a socket has no owner and must not revive RPC.
                if (disposed || connectionEpoch != epoch) {
                    ws?.abort()
                    return@whenComplete
                }
                pendingConnection = null
                if (error != null) {
                    logger.warn("RPC WebSocket connection failed: ${error.message}")
                    consecutiveFailures++
                    if (consecutiveFailures >= MAX_FAILURES_BEFORE_RESTART) {
                        logger.warn("RPC WebSocket reached $consecutiveFailures consecutive failures, triggering restart")
                        consecutiveFailures = 0
                        clientScope.launch {
                            if (!disposed && connectionEpoch == epoch) onPersistentFailure?.invoke()
                        }
                    } else {
                        scheduleReconnect(port)
                    }
                    return@whenComplete
                }
                webSocket = ws
                consecutiveFailures = 0
                logger.info("RPC WebSocket connected to port $port")
                // Re-advertise project roots on every (re)connection so the backend
                // can route cross-IDE requests to this host. Safe to call after the
                // socket is assigned; reconnects re-register automatically.
                try {
                    onConnected?.invoke()
                } catch (e: Exception) {
                    logger.warn("onConnected callback failed", e)
                }
            }
        }
    }

    @Synchronized
    private fun scheduleReconnect(port: Int, delayMs: Long = 3000) {
        if (disposed) return
        reconnectJob?.cancel()
        reconnectJob = clientScope.launch {
            delay(delayMs)
            if (!disposed) {
                logger.info("Attempting RPC WebSocket reconnection...")
                connectInternal(port)
            }
        }
    }

    private inner class RpcWebSocketListener(private val port: Int, private val epoch: Long) : WebSocket.Listener {
        private val messageBuffer = StringBuilder()
        private fun isCurrent(): Boolean = !disposed && connectionEpoch == epoch

        override fun onOpen(webSocket: WebSocket) {
            if (!isCurrent()) { webSocket.abort(); return }
            logger.info("RPC WebSocket opened")
            webSocket.request(1)
        }

        override fun onText(webSocket: WebSocket, data: CharSequence, last: Boolean): CompletionStage<*> {
            if (!isCurrent()) return CompletableFuture.completedFuture(null)
            logger.info("[DEBUG:onText] received data.length=${data.length}, last=$last, preview='${data.toString().take(80)}'")
            messageBuffer.append(data)
            if (last) {
                val message = messageBuffer.toString()
                messageBuffer.clear()
                handleMessage(webSocket, message)
            }
            webSocket.request(1)
            return CompletableFuture.completedFuture(null)
        }

        override fun onClose(webSocket: WebSocket, statusCode: Int, reason: String): CompletionStage<*> {
            synchronized(this@RpcWebSocketClient) {
                if (!isCurrent()) return CompletableFuture.completedFuture(null)
                logger.info("RPC WebSocket closed: $statusCode $reason")
                this@RpcWebSocketClient.webSocket = null
                scheduleReconnect(port)
            }
            return CompletableFuture.completedFuture(null)
        }

        override fun onError(webSocket: WebSocket, error: Throwable) {
            synchronized(this@RpcWebSocketClient) {
                if (!isCurrent()) return
                logger.warn("RPC WebSocket error: ${error.message}")
                this@RpcWebSocketClient.webSocket = null
                scheduleReconnect(port)
            }
        }
    }

    /**
     * Handle incoming JSON-RPC request from Node.js backend.
     * Parse, dispatch to rpcHandler, and send response back.
     */
    private fun handleMessage(ws: WebSocket, message: String) {
        logger.info("[DEBUG:handleMessage] entered, message.length=${message.length}, blank=${message.isBlank()}, preview='${rpcMessagePreviewForLog(message)}'")
        if (message.isBlank()) return

        clientScope.launch {
            try {
                val request = json.parseToJsonElement(message).jsonObject
                val id = request["id"]?.jsonPrimitive?.content
                val method = request["method"]?.jsonPrimitive?.content
                val params = request["params"]?.jsonObject ?: buildJsonObject {}

                if (method == null) {
                    if (id != null) sendError(ws, id, -32600, "Missing method")
                    return@launch
                }

                // A message with no `id` is a JSON-RPC notification: the backend expects
                // no response. These carry one-way Node→Kotlin state pushes such as
                // HOST_MODE_CHANGED (issue #7). Dispatch to the notification callback and
                // never reply — replying to a notification would desync the channel.
                if (id == null) {
                    logger.info("[DEBUG:handleMessage] notification method=$method, params=${rpcParamsForLog(method, params)}")
                    onNotification?.invoke(method, params)
                    return@launch
                }

                logger.info("[DEBUG:handleMessage] method=$method, id=$id, params=${rpcParamsForLog(method, params)}")

                // Past the notification guard above, this is a request with a non-null id,
                // so every path replies (success result or error) exactly once.
                try {
                    val result = dispatchRpc(method, params)
                    sendResult(ws, id, result)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    logger.error("Error executing RPC method '$method'", e)
                    sendError(ws, id, -32000, e.message ?: "Internal error")
                    // Plugin error boundary: an IDE-native RPC handler threw. Forward to the
                    // single Kotlin reporting point (which hands it to Node).
                    onError?.invoke(e, "RpcWebSocketClient.dispatch:$method")
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                logger.warn("Failed to parse RPC message: ${rpcMessagePreviewForLog(message, 200)}")
                onError?.invoke(e, "RpcWebSocketClient.parse")
            }
        }
    }

    /**
     * Dispatch JSON-RPC method to the appropriate RpcHandler method.
     * This is the same dispatch logic that was in NodeProcessManager.handleJsonRpcRequest().
     */
    private suspend fun dispatchRpc(method: String, params: JsonObject): JsonObject {
        return when (method) {
            MessageType.OPEN_FILE -> {
                val path = params["path"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'path' param")
                val line = params["line"]?.jsonPrimitive?.intOrNull
                val column = params["column"]?.jsonPrimitive?.intOrNull
                rpcHandler.openFile(path, line, column)
                buildJsonObject {}
            }
            MessageType.OPEN_DIFF -> {
                val filePath = params["filePath"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'filePath' param")
                val oldContent = params["oldContent"]?.jsonPrimitive?.content ?: ""
                val newContent = params["newContent"]?.jsonPrimitive?.content ?: ""
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                val sessionId = params["sessionId"]?.jsonPrimitive?.content
                val controlRequestId = params["controlRequestId"]?.jsonPrimitive?.content
                rpcHandler.openDiff(filePath, oldContent, newContent, toolUseId, sessionId, controlRequestId)
                buildJsonObject {}
            }
            MessageType.CLOSE_DIFF -> {
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'toolUseId' param")
                rpcHandler.closeDiff(toolUseId)
                buildJsonObject {}
            }
            MessageType.OPEN_DIFF_TAB -> {
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'toolUseId' param")
                rpcHandler.openDiffTab(toolUseId)
                buildJsonObject {}
            }
            MessageType.CLOSE_DIFF_TAB -> {
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'toolUseId' param")
                rpcHandler.closeDiffTab(toolUseId)
                buildJsonObject {}
            }
            MessageType.REFRESH_FILES -> {
                rpcHandler.refreshFiles(parseRefreshFilePaths(params))
                buildJsonObject {}
            }
            MessageType.REVIEW_BASE_CHANGED -> {
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'toolUseId' param")
                val filePath = params["filePath"]?.jsonPrimitive?.content ?: ""
                rpcHandler.reviewBaseChanged(
                    toolUseId,
                    filePath,
                    params["reason"]?.jsonPrimitive?.content ?: "changed",
                    // Absent reads as overlapping: the honest default when the
                    // backend did not say is that the change may matter.
                    params["overlapsAccepted"]?.jsonPrimitive?.content != "false",
                    params["blockedApproval"]?.jsonPrimitive?.content == "true",
                )
                buildJsonObject {}
            }
            MessageType.REDRAW_REVIEW -> {
                val toolUseId = params["toolUseId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'toolUseId' param")
                rpcHandler.redrawReview(
                    toolUseId,
                    params["filePath"]?.jsonPrimitive?.content ?: "",
                    params["oldContent"]?.jsonPrimitive?.content ?: "",
                    params["newContent"]?.jsonPrimitive?.content ?: "",
                )
                buildJsonObject {}
            }
            MessageType.CREATE_SESSION -> {
                val workingDir = params["workingDir"]?.jsonPrimitive?.content ?: ""
                rpcHandler.createSession(workingDir)
                buildJsonObject {}
            }
            MessageType.OPEN_NEW_TAB -> {
                val workingDir = params["workingDir"]?.jsonPrimitive?.content ?: ""
                logger.info("[DEBUG:RpcWS] OPEN_NEW_TAB received, params=$params, resolved workingDir='$workingDir'")
                rpcHandler.openNewTab(workingDir)
                buildJsonObject {}
            }
            MessageType.OPEN_SESSION -> {
                val sessionId = params["sessionId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'sessionId' param")
                val workingDir = params["workingDir"]?.jsonPrimitive?.content
                rpcHandler.openSession(sessionId, workingDir)
                buildJsonObject {}
            }
            MessageType.SET_TAB_NAME -> {
                val panelId = params["panelId"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'panelId' param")
                // An absent name is the same as an empty one: both mean "clear it".
                val name = params["name"]?.jsonPrimitive?.content ?: ""
                rpcHandler.setTabName(panelId, name)
                buildJsonObject {}
            }
            MessageType.OPEN_SETTINGS -> {
                val workingDir = params["workingDir"]?.jsonPrimitive?.content ?: ""
                // Which settings page the tab should land on; absent → landing page.
                val path = params["path"]?.jsonPrimitive?.content
                logger.info("[DEBUG:RpcWS] OPEN_SETTINGS received, params=$params, resolved workingDir='$workingDir', path='$path'")
                rpcHandler.openSettings(workingDir, path)
                buildJsonObject {}
            }
            MessageType.OPEN_TERMINAL -> {
                val workingDir = params["workingDir"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'workingDir' param")
                rpcHandler.openTerminal(workingDir)
                buildJsonObject {}
            }
            MessageType.OPEN_DEV_TOOLS -> {
                rpcHandler.openDevTools()
                buildJsonObject {}
            }
            MessageType.OPEN_URL -> {
                val url = params["url"]?.jsonPrimitive?.content
                    ?: throw IllegalArgumentException("Missing 'url' param")
                rpcHandler.openUrl(url)
                buildJsonObject {}
            }
            MessageType.PICK_FILES -> {
                val mode = params["mode"]?.jsonPrimitive?.content ?: "files"
                val multiple = params["multiple"]?.jsonPrimitive?.booleanOrNull ?: true
                val paths = rpcHandler.pickFiles(mode, multiple)
                buildJsonObject {
                    putJsonArray("paths") {
                        paths.forEach { path -> add(path) }
                    }
                }
            }
            MessageType.REQUIRES_RESTART -> {
                val requires = rpcHandler.requiresRestart()
                buildJsonObject { put("requiresRestart", requires) }
            }
            MessageType.GET_IDE_ROOT -> {
                val workingDir = params["workingDir"]?.jsonPrimitive?.content
                val ideRoot = rpcHandler.getIdeRoot(workingDir)
                buildJsonObject {
                    if (ideRoot != null) put("ideRoot", ideRoot) else put("ideRoot", JsonNull)
                }
            }
            else -> {
                throw IllegalArgumentException("Unknown RPC method: $method")
            }
        }
    }

    private fun sendResult(ws: WebSocket, id: String, result: JsonObject) {
        val response = buildJsonObject {
            put("jsonrpc", "2.0")
            put("id", id)
            put("result", result)
        }
        val text = json.encodeToString(JsonObject.serializer(), response)
        ws.sendText(text, true)
    }

    private fun sendError(ws: WebSocket, id: String, code: Int, message: String) {
        val response = buildJsonObject {
            put("jsonrpc", "2.0")
            put("id", id)
            putJsonObject("error") {
                put("code", code)
                put("message", message)
            }
        }
        val text = json.encodeToString(JsonObject.serializer(), response)
        ws.sendText(text, true)
    }

    @Synchronized
    override fun dispose() {
        if (disposed) return
        disposed = true
        connectionEpoch++
        reconnectJob?.cancel()
        clientScope.cancel()
        pendingConnection?.cancel(true)
        pendingConnection = null
        try {
            // sendClose only closes the output side. A disposed client must
            // also release input immediately, without waiting for its peer.
            webSocket?.abort()
        } catch (e: Exception) {
            logger.debug("Error closing RPC WebSocket: ${e.message}")
        }
        webSocket = null
        logger.info("RpcWebSocketClient disposed")
    }
}

/**
 * Extracts the "paths" string array from REFRESH_FILES params, skipping any
 * non-string entries. Returns an empty list when the param is missing, empty,
 * or not an array. Kept top-level and internal so it can be unit-tested without
 * a live WebSocket.
 */
internal fun parseRefreshFilePaths(params: JsonObject): List<String> {
    val array = params["paths"] as? JsonArray ?: return emptyList()
    return array.mapNotNull { element ->
        (element as? JsonPrimitive)?.takeIf { it.isString }?.content
    }
}

/**
 * Extracts the `hostMode` string from a HOST_MODE_CHANGED notification's params,
 * or null when it is missing or not a string. Kept top-level and internal so it
 * can be unit-tested without a live WebSocket (see HostModeParamTest). The raw
 * value is handed to [com.birkankader.aibridge.hosting.HostModeCache],
 * which maps unknown/missing values to the safe default (issue #7).
 */
internal fun parseHostModeParam(params: JsonObject): String? =
    (params["hostMode"] as? JsonPrimitive)?.takeIf { it.isString }?.content

/**
 * Extracts the stored `uiLanguage` value (e.g. `turkish`) from a UI_LANGUAGE_CHANGED
 * notification's params. Null — also for a missing or non-string value — means the
 * English default, which is what the backend sends when the setting is unset.
 */
internal fun parseUiLanguageParam(params: JsonObject): String? =
    (params["uiLanguage"] as? JsonPrimitive)?.takeIf { it.isString }?.content

/**
 * The leading [limit] characters of an incoming JSON-RPC [message], for the debug log.
 *
 * OPEN_URL's `url` can be an MCP server's OAuth authorization URL, whose `state` and
 * PKCE `code_challenge` stay live until the login ends and idea.log ends up in bug
 * reports, so such a message is not previewed at all. Every other message goes through
 * [redactUrlSecrets] BEFORE it is cut, so a secret straddling the limit leaves no prefix.
 */
internal fun rpcMessagePreviewForLog(message: String, limit: Int = 100): String =
    if (message.contains("\"${MessageType.OPEN_URL}\"")) "<${MessageType.OPEN_URL} message, content not logged>"
    else redactUrlSecrets(message).take(limit)

/**
 * A request's or notification's [params] as the debug log may show them: OPEN_URL's are
 * not printed (see [rpcMessagePreviewForLog]), the rest have secret query parameters masked.
 */
internal fun rpcParamsForLog(method: String, params: JsonObject): String =
    if (method == MessageType.OPEN_URL) "{url=<not logged>}" else redactUrlSecrets(params.toString())
