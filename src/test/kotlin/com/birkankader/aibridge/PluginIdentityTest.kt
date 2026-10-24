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
        assertEquals("https://birkankader.com", vendor.getAttribute("url"))
        assertEquals(1, vendor.attributes.length)

        val implementations = elements("*").flatMap { element ->
            listOf("implementation", "implementationClass", "factoryClass", "serviceImplementation", "instance", "class")
                .map { element.getAttribute(it) }.filter { it.isNotEmpty() }
        }
        assertTrue(implementations.isNotEmpty())
        assertTrue(implementations.all { it.startsWith("com.birkankader.aibridge.") })
    }

    @Test
    fun `the build patches the same vendor website into the descriptor`() {
        // pluginConfiguration.vendor in build.gradle.kts patches plugin.xml at build time; both must agree.
        assertTrue(File("build.gradle.kts").readText().contains("url = \"https://birkankader.com\""))
    }

    @Test
    fun `every icon the plugin loads exists with a dark variant and none keeps the old name`() {
        val fromDescriptor = elements("*").map { it.getAttribute("icon") }.filter { it.startsWith("/") }
        val iconLiteral = Regex("\"(/icons/[^\"]+\\.svg)\"")
        val fromCode = File("src/main/kotlin").walkTopDown()
            .filter { it.isFile && it.extension == "kt" }
            .flatMap { file -> iconLiteral.findAll(file.readText()).map { it.groupValues[1] } }
        val icons = (fromDescriptor + fromCode).toSet()

        assertTrue(icons.containsAll(listOf("/icons/aiBridge.svg", "/icons/aiBridge-unread.svg")), "icons found: $icons")
        icons.forEach { icon ->
            assertTrue(File("src/main/resources", icon).isFile, "missing $icon")
            val dark = icon.removeSuffix(".svg") + "_dark.svg"
            assertTrue(File("src/main/resources", dark).isFile, "missing dark variant of $icon")
        }
        assertEquals(emptyList<String>(), File("src/main/resources/icons").list()!!.filter { it.startsWith("claudeCode") })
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
