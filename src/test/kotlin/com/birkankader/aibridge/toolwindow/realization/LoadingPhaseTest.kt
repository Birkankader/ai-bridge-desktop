package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class LoadingPhaseTest {

    @Test
    fun `BACKEND_START carries expected message`() {
        assertEquals("Starting backend...", LoadingPhase.BACKEND_START.message)
    }

    @Test
    fun `LOCATING_NODE carries expected message`() {
        assertEquals("Locating Node.js...", LoadingPhase.LOCATING_NODE.message)
    }

    @Test
    fun `PREPARING_BACKEND carries expected message`() {
        assertEquals("Preparing backend files...", LoadingPhase.PREPARING_BACKEND.message)
    }

    @Test
    fun `WAITING_FOR_PORT carries expected message`() {
        assertEquals("Waiting for backend to be ready...", LoadingPhase.WAITING_FOR_PORT.message)
    }

    @Test
    fun `LOADING_PAGE carries expected message`() {
        assertEquals("Loading chat...", LoadingPhase.LOADING_PAGE.message)
    }
}
