package com.birkankader.aibridge.statusbar

import com.intellij.openapi.project.Project
import com.intellij.openapi.wm.StatusBarWidget
import com.intellij.openapi.wm.StatusBarWidgetFactory

/**
 * Registers the backend status dot in every project window's status bar.
 * Public platform API only.
 */
class BackendStatusBarWidgetFactory : StatusBarWidgetFactory {

    override fun getId(): String = BackendStatusBarWidget.WIDGET_ID

    override fun getDisplayName(): String = com.birkankader.aibridge.PLUGIN_DISPLAY_NAME

    override fun isAvailable(project: Project): Boolean = true

    override fun createWidget(project: Project): StatusBarWidget = BackendStatusBarWidget(project)
}
