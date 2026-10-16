package com.birkankader.aibridge.bridge

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Assumptions.assumeTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.file.Files
import java.nio.file.Path
import java.time.Duration

class BoundedProcessRunnerTest {
    @TempDir
    lateinit var temp: Path

    private fun shell(command: String): ProcessBuilder {
        assumeTrue(Files.isExecutable(Path.of("/bin/sh")), "real-process fixture requires POSIX sh")
        return ProcessBuilder("/bin/sh", "-c", command).redirectErrorStream(true)
    }

    @Test
    fun `captures UTF-8 output and preserves exit status`() {
        val result = BoundedProcessRunner.run(shell("printf 'merhaba dünya'; exit 7"))
        assertEquals(BoundedProcessRunner.Result("merhaba dünya", 7), result)
    }

    @Test
    fun `drains output larger than a pipe without blocking`() {
        val result = BoundedProcessRunner.run(shell("head -c 262144 /dev/zero"))
        assertEquals(262144, result?.output?.length)
        assertEquals(0, result?.exitCode)
    }

    @Test
    fun `rejects oversized output instead of returning a truncated command result`() {
        assertTimeoutPreemptively(Duration.ofSeconds(5)) {
            assertNull(BoundedProcessRunner.run(shell("head -c 2097152 /dev/zero"), maxOutputBytes = 1024))
        }
    }

    @Test
    fun `times out while stdout is still open and terminates the process`() {
        val pidFile = temp.resolve("pid")
        val builder = shell("echo \$\$ > pid; exec sleep 30").directory(temp.toFile())
        assertTimeoutPreemptively(Duration.ofSeconds(5)) {
            assertNull(BoundedProcessRunner.run(builder, timeoutMillis = 300))
        }
        val pid = Files.readString(pidFile).trim().toLong()
        assertTimeoutPreemptively(Duration.ofSeconds(3)) {
            ProcessHandle.of(pid).ifPresent { it.onExit().get() }
        }
        assertFalse(ProcessHandle.of(pid).map { it.isAlive }.orElse(false))
    }

    @Test
    fun `terminates a shell child holding the output pipe`() {
        val builder = shell("sleep 30 & echo \$! > child; wait").directory(temp.toFile())
        assertTimeoutPreemptively(Duration.ofSeconds(5)) {
            assertNull(BoundedProcessRunner.run(builder, timeoutMillis = 300))
        }
        val pid = Files.readString(temp.resolve("child")).trim().toLong()
        assertTimeoutPreemptively(Duration.ofSeconds(3)) {
            ProcessHandle.of(pid).ifPresent { it.onExit().get() }
        }
    }

    @Test
    fun `closes stdin so commands waiting for input can exit`() {
        assertEquals("", BoundedProcessRunner.run(shell("cat"), timeoutMillis = 1000)?.output)
    }

    @Test
    fun `exited parent does not wait for a detached child to close stdout`() {
        val childFile = temp.resolve("child")
        try {
            assertTimeoutPreemptively(Duration.ofSeconds(3)) {
                val result = BoundedProcessRunner.run(
                    shell("sleep 30 & echo \$! > child; printf done; exit 0").directory(temp.toFile()),
                    timeoutMillis = 500,
                )
                assertEquals(BoundedProcessRunner.Result("done", 0), result)
            }
        } finally {
            if (Files.exists(childFile)) {
                ProcessHandle.of(Files.readString(childFile).trim().toLong())
                    .ifPresent { it.destroyForcibly() }
            }
        }
    }

    @Test
    fun `requires stderr to be drained or discarded`() {
        assertThrows(IllegalArgumentException::class.java) {
            BoundedProcessRunner.run(ProcessBuilder("unused"))
        }
    }
}
