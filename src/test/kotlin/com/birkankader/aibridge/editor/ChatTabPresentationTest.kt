package com.birkankader.aibridge.editor

import com.intellij.openapi.project.Project
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import java.lang.reflect.Proxy

class ChatTabPresentationTest {
    @Test
    fun `first webview title refreshes only its tab while retaining the restore address`() {
        val file = ClaudeCodeVirtualFile("new-chat")
        val url = file.url
        var refreshes = 0

        // Real startup: the native default is the full plugin name, while the
        // new-session WebView reports the short app name before the first send.
        ChatTabPresentation.updateTitle(file, "Köprü") { refreshes++ }

        assertEquals("Köprü", ClaudeCodeEditorTabTitleProvider.titleFor(file))
        assertEquals(1, refreshes)
        assertEquals(url, file.url)
    }

    @Test
    fun `duplicate browser title callbacks do not refresh the tab again`() {
        val file = ClaudeCodeVirtualFile("repeated-title")
        var refreshes = 0
        repeat(10) { ChatTabPresentation.updateTitle(file, "Köprü") { refreshes++ } }
        assertEquals(1, refreshes)
    }

    @Test
    fun `titles differing beyond the visible truncation do not refresh again`() {
        val prefix = "abcdefghijklmnopqrst"
        val file = ClaudeCodeVirtualFile("long-title", initialTitle = prefix + "first")
        var refreshes = 0
        ChatTabPresentation.updateTitle(file, prefix + "second") { refreshes++ }
        assertEquals(prefix + "…", file.presentableName)
        assertEquals(0, refreshes)
    }

    @Test
    fun `conversation change and clearing a custom title refresh only the relevant tab`() {
        val first = ClaudeCodeVirtualFile("first", initialTitle = "Custom title")
        val second = ClaudeCodeVirtualFile("second", initialTitle = "Other chat")
        var refreshes = 0
        ChatTabPresentation.updateTitle(first, "Conversation title") { refreshes++ }
        ChatTabPresentation.updateTitle(first, "Köprü") { refreshes++ }
        assertEquals(2, refreshes)
        assertEquals("Other chat", second.presentableName)
    }

    @Test
    fun `late title for a disposed project does not access editor services or change the model`() {
        val disposedProject = Proxy.newProxyInstance(
            Project::class.java.classLoader, arrayOf(Project::class.java),
        ) { _, method, _ ->
            if (method.name == "isDisposed") true else error("Unexpected project access: ${method.name}")
        } as Project
        val file = ClaudeCodeVirtualFile("closed-project", initialTitle = "Stored title")
        ChatTabPresentation.updateTitle(disposedProject, file, "Late title")
        assertEquals("Stored title", file.presentableName)
    }
}
