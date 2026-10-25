package com.birkankader.aibridge.statusbar

import com.birkankader.aibridge.services.NodeBackendService
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.project.Project
import com.intellij.openapi.wm.CustomStatusBarWidget
import com.intellij.openapi.wm.IconLikeCustomStatusBarWidget
import com.intellij.openapi.wm.StatusBar
import com.intellij.ui.JBColor
import com.intellij.util.ui.ColorIcon
import java.awt.Cursor
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import javax.swing.JComponent
import javax.swing.JLabel

/**
 * Status-bar dot for the project root's backend.
 * Useful in EVERY mode, not only D: it is a window into backend liveness
 * without opening the sidebar. The dot encodes pure runtime state
 * ([BackendDotState]); clicking opens the [BackendStatusPopup] card.
 *
 * Each project window's widget tracks its own root's backend (one backend per
 * `project.basePath`); updates arrive over [NodeBackendService]'s state
 * listeners — no polling.
 *
 * It owns its Swing component instead of returning a `StatusBarWidget.IconPresentation`:
 * the presentation's click hook (`getClickConsumer`) is typed with
 * `com.intellij.util.Consumer`, which the platform deprecated in 2023.1 — the
 * oldest build this plugin supports — and no non-deprecated override of it
 * exists in the supported range. A custom widget gets the same dot and popup
 * through public, non-deprecated API: the platform frames the component and the
 * widget owns its click.
 */
class BackendStatusBarWidget(private val project: Project) : CustomStatusBarWidget, IconLikeCustomStatusBarWidget {

    private val service = NodeBackendService.getInstance()

    /** The dot itself: the platform puts this component in the status bar. */
    private val dot = object : JLabel() {
        init {
            isOpaque = false
            cursor = Cursor.getPredefinedCursor(Cursor.HAND_CURSOR)
            addMouseListener(object : MouseAdapter() {
                override fun mouseClicked(event: MouseEvent) {
                    BackendStatusPopup(project).showAbove(event.component)
                }
            })
        }
    }

    private val stateListener: (String) -> Unit = { changedBasePath ->
        if (changedBasePath == project.basePath) {
            ApplicationManager.getApplication().invokeLater { refresh() }
        }
    }

    override fun ID(): String = WIDGET_ID

    override fun getComponent(): JComponent = dot

    override fun install(statusBar: StatusBar) {
        service.addBackendStateListener(stateListener)
        refresh()
    }

    override fun dispose() {
        service.removeBackendStateListener(stateListener)
    }

    /** Repaint the dot and its tooltip from the backend's current state. */
    private fun refresh() {
        val lifecycle = lifecycle()
        val keptAlive = keptAlive()
        val color = when (BackendDotState.compute(lifecycle, keptAlive)) {
            BackendDotState.DotState.GREEN -> JBColor(0x59A869, 0x499C54)
            BackendDotState.DotState.YELLOW -> JBColor(0xEDA200, 0xF0A732)
            BackendDotState.DotState.GRAY -> JBColor(0x9AA7B0, 0x6E6E6E)
            BackendDotState.DotState.RED -> JBColor(0xDB5860, 0xC75450)
        }
        dot.icon = ColorIcon(ICON_SIZE, color)
        dot.toolTipText = BackendDotState.tooltip(lifecycle, keptAlive)
        dot.repaint()
    }

    private fun lifecycle() = project.basePath?.let { service.lifecycleOf(it) }

    // Whether this backend is under the keep-alive regime: the gate is up exactly
    // while the IDE owns it — i.e. while this widget's project is open. A DEAD
    // backend while the project is still open is the error (RED) state; once the
    // project is gone the backend is expected to retire (GRAY, not an error).
    private fun keptAlive(): Boolean = project.isOpen

    companion object {
        const val WIDGET_ID = "AiBridge.BackendStatus"
        private const val ICON_SIZE = 10
    }
}
