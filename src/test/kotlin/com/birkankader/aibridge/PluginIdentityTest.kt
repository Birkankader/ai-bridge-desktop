package com.birkankader.aibridge

import com.birkankader.aibridge.bridge.PluginResourceExtractor
import com.birkankader.aibridge.editor.ClaudeCodeEditorProvider
import com.birkankader.aibridge.editor.ClaudeCodeFileSystem
import com.birkankader.aibridge.hosting.ToolWindowHost
import com.birkankader.aibridge.services.EditorTabStateService
import com.birkankader.aibridge.statusbar.BackendStatusBarWidget
import com.intellij.openapi.components.State
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/** Independent installation must not attach to another plugin's registered UI or state. */
class PluginIdentityTest {
    private val descriptor = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        .parse(File("src/main/resources/META-INF/plugin.xml"))

    private fun elements(tag: String): List<Element> {
        val nodes = descriptor.getElementsByTagName(tag)
        return (0 until nodes.length).map { nodes.item(it) as Element }
    }

    @Test
    fun `descriptor owns its plugin and implementation namespace`() {
        assertEquals("com.birkankader.ai-bridge", elements("id").single().textContent)
        assertEquals(PluginResourceExtractor.PLUGIN_ID, elements("id").single().textContent)
        assertEquals(PLUGIN_DESCRIPTOR_NAME, elements("name").single().textContent)
        val vendor = elements("vendor").single()
        assertEquals("Birkan Kader", vendor.textContent)
        assertEquals(0, vendor.attributes.length)

        val implementations = elements("*").flatMap { element ->
            listOf("implementation", "implementationClass", "factoryClass", "serviceImplementation", "instance", "class")
                .map { element.getAttribute(it) }.filter { it.isNotEmpty() }
        }
        assertTrue(implementations.isNotEmpty())
        assertTrue(implementations.all { it.startsWith("com.birkankader.aibridge.") })
    }

    @Test
    fun `actions tool windows editor and filesystem have private registrations`() {
        val actions = elements("action").map { it.getAttribute("id") }
        assertTrue(actions.isNotEmpty())
        assertTrue(actions.all { it.startsWith("AiBridge.") })
        assertEquals(actions.size, actions.toSet().size)
        assertEquals(setOf("AiBridge.Chat", "AiBridge.Sessions"), elements("toolWindow").map { it.getAttribute("id") }.toSet())
        assertEquals("AiBridge.Chat", ToolWindowHost.TOOL_WINDOW_ID)
        assertEquals("ai-bridge-chat", elements("virtualFileSystem").single().getAttribute("key"))
        assertEquals("ai-bridge-chat", ClaudeCodeFileSystem.PROTOCOL)
        assertEquals("AiBridgeChatEditor", ClaudeCodeEditorProvider().getEditorTypeId())
        assertEquals("AiBridge.BackendStatus", BackendStatusBarWidget.WIDGET_ID)
    }

    @Test
    fun `editor persistence is separate from previously installed plugins`() {
        val state = EditorTabStateService::class.java.getAnnotation(State::class.java)
        assertEquals("AiBridgeEditorTabs", state.name)
        assertEquals(listOf("aiBridgeEditorTabs.xml"), state.storages.map { it.value })
    }
}
