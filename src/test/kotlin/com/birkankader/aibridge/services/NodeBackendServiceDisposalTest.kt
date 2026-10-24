package com.birkankader.aibridge.services

import com.birkankader.aibridge.bridge.NoopRpcHandler
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Test

class NodeBackendServiceDisposalTest {
    @Test
    fun `disposed service cannot register or restart backend work`() {
        val service = NodeBackendService()
        service.dispose()
        service.prewarmResources()
        service.addProgressListener("/fixture", "panel") {}
        service.ensureStarted("/fixture", "panel", NoopRpcHandler)
        service.restart("/fixture")
        assertNull(service.lifecycleOf("/fixture"))
        service.dispose()
    }

    @Test
    fun `stalled-start cleanup and port waits need a registered backend`() {
        val service = NodeBackendService()
        try {
            assertFalse(service.abandonStalledStart("/never-started", generation = 1))
            assertThrows(IllegalStateException::class.java) {
                runBlocking { service.awaitPortAcrossRestarts("/never-started", timeoutPerSpawnMs = 10) }
            }
        } finally {
            service.dispose()
        }
    }
}
