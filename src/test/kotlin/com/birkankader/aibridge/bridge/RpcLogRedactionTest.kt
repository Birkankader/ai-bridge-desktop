package com.birkankader.aibridge.bridge

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

/**
 * What [RpcWebSocketClient] may write to idea.log about an incoming JSON-RPC message.
 * OPEN_URL carries a URL the user is sent to, and for an MCP server that is its OAuth
 * authorization URL: `state` and the PKCE `code_challenge` stay live until the login
 * ends, and users attach idea.log to bug reports.
 */
class RpcLogRedactionTest {

    private val authUrl =
        "https://auth.example.com/authorize?response_type=code&client_id=aib&state=STATE_SECRET" +
            "&code_challenge=CHALLENGE_SECRET&redirect_uri=http%3A%2F%2Flocalhost%3A41234%2Fcallback"

    private val openUrlMessage =
        """{"jsonrpc":"2.0","id":"rpc-3","method":"OPEN_URL","params":{"url":"$authUrl"}}"""

    @Test
    fun `an OPEN_URL message is not previewed at all`() {
        val preview = rpcMessagePreviewForLog(openUrlMessage)

        assertTrue(preview.contains("OPEN_URL"), "got: $preview")
        assertFalse(preview.contains("auth.example.com"), "got: $preview")
        assertFalse(preview.contains("STATE_SECRET"), "got: $preview")
        assertFalse(preview.contains("41234"), "got: $preview")
    }

    @Test
    fun `an OPEN_URL message is not previewed whatever the key spacing`() {
        val spaced = """{ "jsonrpc" : "2.0", "method" : "OPEN_URL", "id" : "rpc-3", "params" : { "url" : "$authUrl" } }"""

        assertFalse(rpcMessagePreviewForLog(spaced, limit = 400).contains("auth.example.com"))
    }

    @Test
    fun `another message keeps its first characters, cut to the limit`() {
        val message = """{"jsonrpc":"2.0","id":"rpc-4","method":"GET_IDE_ROOT","params":{"workingDir":"/home/u/proj"}}"""

        assertEquals(message.take(100), rpcMessagePreviewForLog(message))
        assertEquals(message.take(20), rpcMessagePreviewForLog(message, limit = 20))
    }

    @Test
    fun `a secret query parameter in another message is masked before the cut`() {
        // The limit falls inside the value: cutting first would leave its unmasked prefix.
        val message = """{"method":"X","params":{"u":"http://h/p?state=ABCDEFGH"}}"""
        val limit = message.indexOf("ABCDEFGH") + 3

        val preview = rpcMessagePreviewForLog(message, limit)

        assertFalse(preview.contains("ABC"), "got: $preview")
        assertTrue(preview.contains("state=<re"), "got: $preview")
        assertEquals(limit, preview.length)
    }

    @Test
    fun `OPEN_URL params are not printed`() {
        val params = Json.parseToJsonElement("""{"url":"$authUrl"}""").jsonObject

        val text = rpcParamsForLog(MessageType.OPEN_URL, params)

        assertFalse(text.contains("auth.example.com"), "got: $text")
        assertFalse(text.contains("STATE_SECRET"), "got: $text")
        assertFalse(text.contains("CHALLENGE_SECRET"), "got: $text")
    }

    @Test
    fun `other params are printed with secret query parameters masked`() {
        val params = Json.parseToJsonElement(
            """{"workingDir":"/home/u/proj","link":"http://h/p?pair=PAIR_SECRET&keep=1"}""",
        ).jsonObject

        val text = rpcParamsForLog(MessageType.OPEN_SETTINGS, params)

        assertTrue(text.contains("/home/u/proj"), "got: $text")
        assertTrue(text.contains("keep=1"), "got: $text")
        assertFalse(text.contains("PAIR_SECRET"), "got: $text")
    }
}
