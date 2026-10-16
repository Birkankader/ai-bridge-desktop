package com.birkankader.aibridge.services

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import java.awt.Component
import java.awt.event.HierarchyEvent

class PanelVisibilityObserverTest {
    private class Panel : Component() {
        var shown = true
        override fun isShowing(): Boolean = shown
        fun changeShowing(value: Boolean) {
            shown = value
            dispatchEvent(HierarchyEvent(this, HierarchyEvent.HIERARCHY_CHANGED, this, null, HierarchyEvent.SHOWING_CHANGED.toLong()))
        }
    }

    @Test
    fun `reports tab hide and show without repeated identical updates`() {
        val panel = Panel()
        val updates = mutableListOf<Boolean>()
        val observer = PanelVisibilityObserver(panel) { updates.add(it) }
        observer.refresh(force = true)
        panel.changeShowing(false)
        panel.changeShowing(false)
        panel.changeShowing(true)
        assertEquals(listOf(true, false, true), updates)
        observer.dispose()
    }

    @Test
    fun `reload receives current visibility and disposal cancels later callbacks`() {
        val panel = Panel()
        val updates = mutableListOf<Boolean>()
        val observer = PanelVisibilityObserver(panel) { updates.add(it) }
        panel.changeShowing(false)
        observer.refresh(force = true)
        observer.dispose()
        panel.changeShowing(true)
        observer.refresh(force = true)
        assertEquals(listOf(false, false), updates)
        assertEquals(0, panel.hierarchyListeners.size)
    }
}
