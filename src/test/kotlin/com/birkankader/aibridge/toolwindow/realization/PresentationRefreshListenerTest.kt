package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import java.awt.event.ComponentEvent
import java.awt.event.HierarchyEvent
import javax.swing.JPanel

class PresentationRefreshListenerTest {

    @Test
    fun `shown component asks for a refresh and stops after dispose`() {
        val panel = JPanel()
        val reasons = mutableListOf<String>()
        val listener = PresentationRefreshListener(panel) { reasons.add(it) }

        panel.dispatchEvent(ComponentEvent(panel, ComponentEvent.COMPONENT_SHOWN))
        assertEquals(listOf("shown"), reasons)

        listener.dispose()
        panel.dispatchEvent(ComponentEvent(panel, ComponentEvent.COMPONENT_SHOWN))
        assertEquals(listOf("shown"), reasons, "a disposed listener must stay silent")
        // Idempotent: a second dispose must not throw.
        listener.dispose()
    }

    @Test
    fun `hidden component does not refresh on hierarchy or resize changes`() {
        val panel = JPanel()
        val reasons = mutableListOf<String>()
        val listener = PresentationRefreshListener(panel) { reasons.add(it) }

        // Not in any window, so isShowing is false: nothing to repaint yet.
        panel.dispatchEvent(
            HierarchyEvent(panel, HierarchyEvent.HIERARCHY_CHANGED, panel, null, HierarchyEvent.SHOWING_CHANGED.toLong()),
        )
        panel.dispatchEvent(ComponentEvent(panel, ComponentEvent.COMPONENT_RESIZED))
        assertEquals(emptyList<String>(), reasons)
        listener.dispose()
    }
}
