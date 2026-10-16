package com.birkankader.aibridge.services

import com.birkankader.aibridge.bridge.NoopRpcHandler
import org.junit.jupiter.api.Assertions.assertNull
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
}
