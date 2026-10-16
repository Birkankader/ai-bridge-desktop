package com.birkankader.aibridge.bridge

import com.intellij.openapi.util.SystemInfo

/** One emergency Windows tree kill, restricted to the Process this manager owns. */
internal class OwnedBackendTreeTerminator(
    private val isWindows: Boolean = SystemInfo.isWindows,
    private val runCommand: (List<String>, Long) -> Boolean = { command, timeoutMs ->
        BoundedProcessRunner.run(
            ProcessBuilder(command).redirectErrorStream(true),
            timeoutMillis = timeoutMs,
            maxOutputBytes = 65_536,
        )?.exitCode == 0
    },
) {
    fun terminate(process: Process): Boolean {
        if (!isWindows || !process.isAlive) return false
        val pid = process.pid()
        if (pid <= 0) return false
        val command = listOf("taskkill.exe", "/PID", pid.toString(), "/T", "/F")
        // Keep the parent alive until taskkill can enumerate its descendants.
        // Recheck the same owned handle immediately before launching the helper.
        if (!process.isAlive) return false
        return runCommand(command, 1_500)
    }
}
