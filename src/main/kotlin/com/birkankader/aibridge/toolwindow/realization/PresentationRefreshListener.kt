package com.birkankader.aibridge.toolwindow.realization

import java.awt.Component
import java.awt.Window
import java.awt.event.ComponentAdapter
import java.awt.event.ComponentEvent
import java.awt.event.HierarchyEvent
import java.awt.event.HierarchyListener
import java.awt.event.WindowAdapter
import java.awt.event.WindowEvent
import java.beans.PropertyChangeListener
import javax.swing.SwingUtilities

/**
 * Reports the moments an off-screen (OSR) browser must deliver a fresh full frame
 * at the current size and scale: the panel becomes visible again (editor or tool
 * window tab switch), its window comes back from the taskbar or regains focus,
 * the component is resized, or the window moves to a screen with another scale.
 *
 * Without this the panel keeps showing CEF's last bitmap, stretched to the new
 * bounds — pixelated text that only sharpens once the mouse moves over the panel
 * or the backup timer fires seconds later.
 *
 * Pure AWT, so it can be tested without JCEF. Listeners follow the component when
 * a tab is moved to another window; everything is removed in [dispose]. All
 * callbacks arrive on the EDT.
 */
internal class PresentationRefreshListener(
    private val component: Component,
    private val onRefreshNeeded: (reason: String) -> Unit,
) {
    private var window: Window? = null
    private var disposed = false

    private val windowListener = object : WindowAdapter() {
        override fun windowDeiconified(e: WindowEvent?) = onRefreshNeeded("deiconified")
        override fun windowActivated(e: WindowEvent?) = onRefreshNeeded("activated")
        override fun windowStateChanged(e: WindowEvent?) {
            // Restoring a maximized or minimized window changes the frame size and,
            // on Windows, may drop the backing surface; refresh on the way back.
            if (e != null && e.newState and java.awt.Frame.ICONIFIED == 0) onRefreshNeeded("state")
        }
    }

    // A new GraphicsConfiguration means another monitor, often with another
    // scale factor: CEF keeps rendering at the old one until told.
    private val screenListener = PropertyChangeListener { onRefreshNeeded("screen") }

    private val hierarchyListener = HierarchyListener { event ->
        val flags = event.changeFlags
        if (flags and (HierarchyEvent.PARENT_CHANGED or HierarchyEvent.DISPLAYABILITY_CHANGED).toLong() != 0L) {
            attachWindow()
        }
        if (flags and HierarchyEvent.SHOWING_CHANGED.toLong() != 0L && component.isShowing) {
            onRefreshNeeded("shown")
        }
    }

    private val componentListener = object : ComponentAdapter() {
        override fun componentResized(e: ComponentEvent?) {
            if (component.isShowing) onRefreshNeeded("resized")
        }
        override fun componentShown(e: ComponentEvent?) = onRefreshNeeded("shown")
    }

    init {
        component.addHierarchyListener(hierarchyListener)
        component.addComponentListener(componentListener)
        attachWindow()
    }

    private fun attachWindow() {
        if (disposed) return
        val next = SwingUtilities.getWindowAncestor(component)
        if (next === window) return
        detachWindow()
        window = next
        next?.addWindowListener(windowListener)
        next?.addWindowStateListener(windowListener)
        next?.addPropertyChangeListener("graphicsConfiguration", screenListener)
    }

    private fun detachWindow() {
        window?.removeWindowListener(windowListener)
        window?.removeWindowStateListener(windowListener)
        window?.removePropertyChangeListener("graphicsConfiguration", screenListener)
        window = null
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        component.removeHierarchyListener(hierarchyListener)
        component.removeComponentListener(componentListener)
        detachWindow()
    }
}
