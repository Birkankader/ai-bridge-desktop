package com.birkankader.aibridge.bridge

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream

class OwnedBackendTreeTerminatorTest {
    private class OwnedProcess : Process() {
        var alive = true
        var onPid: () -> Long = { 12345L }
        override fun pid() = onPid()
        override fun isAlive() = alive
        override fun getOutputStream() = ByteArrayOutputStream()
        override fun getInputStream() = ByteArrayInputStream(byteArrayOf())
        override fun getErrorStream() = ByteArrayInputStream(byteArrayOf())
        override fun waitFor() = 0
        override fun exitValue() = 0
        override fun destroy() { alive = false }
    }

    @Test
    fun `Windows emergency command targets only the owned PID and uses one 1500ms attempt`() {
        val calls = mutableListOf<Pair<List<String>, Long>>()
        val terminator = OwnedBackendTreeTerminator(isWindows = true, runCommand = { args, timeout ->
            calls += args to timeout
            true
        })
        assertTrue(terminator.terminate(OwnedProcess()))
        assertEquals(listOf(listOf("taskkill.exe", "/PID", "12345", "/T", "/F") to 1500L), calls)
    }

    @Test
    fun `helper timeout is returned without retrying or widening the target`() {
        var calls = 0
        val terminator = OwnedBackendTreeTerminator(isWindows = true, runCommand = { _, timeout ->
            calls++
            assertEquals(1500L, timeout)
            false
        })
        assertFalse(terminator.terminate(OwnedProcess()))
        assertEquals(1, calls)
    }

    @Test
    fun `already exited process is never inspected or targeted`() {
        val process = OwnedProcess().apply { alive = false; onPid = { error("must not read an exited PID") } }
        val terminator = OwnedBackendTreeTerminator(isWindows = true, runCommand = { _, _ -> error("must not run") })
        assertFalse(terminator.terminate(process))
    }

    @Test
    fun `exit while resolving owned PID is rechecked immediately before launching`() {
        val process = OwnedProcess().apply { onPid = { alive = false; 12345L } }
        val terminator = OwnedBackendTreeTerminator(isWindows = true, runCommand = { _, _ -> error("must not run") })
        assertFalse(terminator.terminate(process))
    }

    @Test
    fun `non Windows never starts a taskkill helper`() {
        val process = OwnedProcess().apply { onPid = { error("must not inspect") } }
        val terminator = OwnedBackendTreeTerminator(isWindows = false, runCommand = { _, _ -> error("must not run") })
        assertFalse(terminator.terminate(process))
    }
}
