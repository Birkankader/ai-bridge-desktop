package com.birkankader.aibridge.services

import com.intellij.openapi.Disposable
import java.awt.Component
import java.awt.event.HierarchyEvent
import java.awt.event.HierarchyListener

/** Holder-scoped, event-driven visibility; survives tab moves and never polls. */
internal class PanelVisibilityObserver(
    private val component: Component,
    private val publish: (Boolean) -> Unit,
) : Disposable {
    private var disposed = false
    private var lastVisible: Boolean? = null
    private val listener = HierarchyListener { event ->
        if (event.changeFlags and HierarchyEvent.SHOWING_CHANGED.toLong() != 0L) refresh()
    }

    init {
        component.addHierarchyListener(listener)
    }

    /** A new document needs the initial state even if the native tab did not move. */
    fun refresh(force: Boolean = false) {
        if (disposed) return
        val visible = component.isShowing
        if (force || lastVisible != visible) {
            lastVisible = visible
            publish(visible)
        }
    }

    override fun dispose() {
        disposed = true
        component.removeHierarchyListener(listener)
    }
}
