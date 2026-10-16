package com.birkankader.aibridge.services

import com.birkankader.aibridge.bridge.*
import com.intellij.openapi.components.Service
import com.intellij.openapi.diagnostic.Logger
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.SystemInfo
import com.intellij.util.EnvironmentUtil
import kotlinx.coroutines.*
import java.io.File

/**
 * Project-scoped utility for Claude CLI detection and validation.
 * Process management is handled per-tab by WebViewBridge.
 */
@Service(Service.Level.PROJECT)
class ClaudeCliService(private val project: Project) {
    private val logger = Logger.getInstance(ClaudeCliService::class.java)

    sealed class ServiceError {
        data class CliNotFound(val searchPaths: List<String>) : ServiceError()
        data class InvalidVersion(val version: String, val minVersion: String) : ServiceError()
        data class ProcessFailed(val reason: String, val exitCode: Int?) : ServiceError()
        data class ParseError(val line: String, val error: String) : ServiceError()
    }

    /**
     * Detect Claude CLI path.
     * Tries PATH-based resolution first ("claude"), falls back to well-known locations.
     */
    fun detectCliPath(): String? {
        // 1. Environment variable override
        System.getenv("CLAUDE_CODE_PATH")?.let { envPath ->
            if (File(envPath).exists() && File(envPath).canExecute()) {
                logger.info("Found Claude CLI via CLAUDE_CODE_PATH: $envPath")
                return envPath
            }
        }

        // 2. PATH lookup via shell command (EnvironmentUtil provides full shell PATH)
        try {
            val command = if (SystemInfo.isWindows) arrayOf("cmd", "/c", "where", "claude") else arrayOf("which", "claude")
            val pb = ProcessBuilder(*command).redirectErrorStream(true)
            pb.environment()["PATH"] = EnvironmentUtil.getEnvironmentMap()["PATH"] ?: System.getenv("PATH") ?: ""
            val result = BoundedProcessRunner.run(pb)
            val firstLine = result?.output?.lineSequence()?.firstOrNull()?.trim().orEmpty()
            if (result?.exitCode == 0 && firstLine.isNotBlank() && File(firstLine).exists()) {
                logger.info("Found Claude CLI in PATH: $firstLine")
                return firstLine
            }
        } catch (e: Exception) {
            logger.debug("PATH lookup for claude failed: ${e.message}")
        }

        // 3. Well-known locations
        val wellKnownPaths = if (SystemInfo.isWindows) {
            val appData = System.getenv("APPDATA") ?: ""
            val localAppData = System.getenv("LOCALAPPDATA") ?: ""
            listOf(
                "$appData\\npm\\claude.cmd",
                "$localAppData\\volta\\bin\\claude.exe",
                "$localAppData\\fnm\\aliases\\default\\bin\\claude.exe",
            )
        } else {
            val home = System.getenv("HOME") ?: return null
            listOf(
                "/usr/local/bin/claude",
                "/opt/homebrew/bin/claude",
                "$home/.claude/bin/claude",
                "$home/.volta/bin/claude",
                "$home/.nvm/current/bin/claude",
                "$home/.fnm/aliases/default/bin/claude",
                "$home/.local/bin/claude",
                "$home/.npm/bin/claude",
            )
        }

        wellKnownPaths.firstOrNull { File(it).exists() && File(it).canExecute() }?.let { found ->
            logger.info("Found Claude CLI at: $found")
            return found
        }

        logger.warn("Claude CLI not found in PATH or standard locations")
        return null
    }

    /**
     * Validate CLI version
     */
    suspend fun validateVersion(cliPath: String): Boolean = withContext(Dispatchers.IO) {
        return@withContext try {
            val result = BoundedProcessRunner.run(
                ProcessBuilder(cliPath, "--version").redirectErrorStream(true),
            )
            val isValid = result?.exitCode == 0 && result.output.isNotBlank()

            if (!isValid) {
                logger.warn("CLI version command failed or returned no usable output")
            }

            isValid
        } catch (e: Exception) {
            logger.error("Failed to validate CLI version", e)
            false
        }
    }
}
