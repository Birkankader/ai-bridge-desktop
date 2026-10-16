package com.birkankader.aibridge.bridge

import java.io.ByteArrayOutputStream
import java.util.concurrent.TimeUnit

/** Runs short discovery commands; never use this for the long-lived agent backend. */
internal object BoundedProcessRunner {
    data class Result(val output: String, val exitCode: Int)

    /**
     * Drain available stdout while waiting for exit, without an EOF-blocking read
     * or a reader thread that could block cleanup while a child holds the pipe.
     * Process exit completes the command; detached children do not extend its life.
     * Oversized output is rejected rather than parsed as a partial value.
     * Callers must merge or discard stderr; keeping an unread stderr pipe can stall.
     */
    fun run(
        builder: ProcessBuilder,
        timeoutMillis: Long = 10_000,
        maxOutputBytes: Int = 1_048_576,
    ): Result? {
        require(timeoutMillis > 0)
        require(maxOutputBytes > 0)
        require(builder.redirectErrorStream() || builder.redirectError() != ProcessBuilder.Redirect.PIPE)
        val process = builder.start()
        val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(timeoutMillis)
        try {
            process.outputStream.close()
            val input = process.inputStream
            val bytes = ByteArrayOutputStream(minOf(maxOutputBytes, 8192))
            val buffer = ByteArray(8192)
            while (true) {
                if (remaining(deadline) == 0L) return null
                val available = input.available()
                if (available > 0) {
                    val count = input.read(buffer, 0, minOf(available, buffer.size))
                    if (count > 0) {
                        if (count > maxOutputBytes - bytes.size()) return null
                        bytes.write(buffer, 0, count)
                    }
                    continue
                }
                if (!process.isAlive) {
                    // Recheck after observing exit: its last write can arrive
                    // between the available() call and the liveness check.
                    if (input.available() > 0) continue
                    return Result(bytes.toString(Charsets.UTF_8), process.exitValue())
                }
                // This waits instead of spinning while a quiet command is running.
                process.waitFor(minOf(remaining(deadline), 10_000_000), TimeUnit.NANOSECONDS)
            }
        } catch (interrupted: InterruptedException) {
            Thread.currentThread().interrupt()
            throw interrupted
        } finally {
            // Terminate children before the parent: a shell child may hold stdout
            // open and prevent the reader from reaching EOF after parent teardown.
            if (process.isAlive) {
                val children = process.descendants().use { it.toList() }
                children.asReversed().forEach { child -> runCatching { child.destroyForcibly() } }
                process.destroyForcibly()
            }
            runCatching { process.inputStream.close() }
            runCatching { process.errorStream.close() }
            runCatching { process.outputStream.close() }
        }
    }

    private fun remaining(deadline: Long): Long = (deadline - System.nanoTime()).coerceAtLeast(0)
}
