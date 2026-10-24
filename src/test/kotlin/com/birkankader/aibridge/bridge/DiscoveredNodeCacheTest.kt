package com.birkankader.aibridge.bridge

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class DiscoveredNodeCacheTest {

    private val existing = mutableSetOf<String>()
    private val cache = DiscoveredNodeCache(isUsable = { it in existing })
    private var discoveries = 0

    private fun discoverAs(path: String?): () -> String? = { discoveries += 1; path }

    @Test
    fun `a respawn reuses the node found by the previous one`() {
        existing += "C:\\Program Files\\nodejs\\node.exe"
        assertEquals("C:\\Program Files\\nodejs\\node.exe", cache.getOrDiscover("PATH-A", discoverAs("C:\\Program Files\\nodejs\\node.exe")))
        assertEquals("C:\\Program Files\\nodejs\\node.exe", cache.getOrDiscover("PATH-A", discoverAs("other")))
        assertEquals(1, discoveries)
    }

    @Test
    fun `a node that disappeared is looked up again`() {
        existing += "/old/node"
        cache.getOrDiscover("PATH-A", discoverAs("/old/node"))
        existing.clear()
        existing += "/new/node"
        assertEquals("/new/node", cache.getOrDiscover("PATH-A", discoverAs("/new/node")))
        assertEquals(2, discoveries)
    }

    @Test
    fun `a different search PATH is looked up on its own`() {
        existing += setOf("/a/node", "/b/node")
        cache.getOrDiscover("PATH-A", discoverAs("/a/node"))
        assertEquals("/b/node", cache.getOrDiscover("PATH-B", discoverAs("/b/node")))
        assertEquals(2, discoveries)
    }

    @Test
    fun `not finding node is not remembered, so installing it and retrying works`() {
        assertNull(cache.getOrDiscover("PATH-A", discoverAs(null)))
        existing += "/installed/node"
        assertEquals("/installed/node", cache.getOrDiscover("PATH-A", discoverAs("/installed/node")))
        assertEquals(2, discoveries)
    }
}
