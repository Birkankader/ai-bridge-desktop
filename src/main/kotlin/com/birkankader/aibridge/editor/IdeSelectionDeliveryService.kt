package com.birkankader.aibridge.editor

import com.intellij.openapi.Disposable
import com.intellij.openapi.components.Service
import com.intellij.openapi.project.Project
import com.intellij.util.Alarm
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

/** Project/plugin disposal owns the debounce alarm and all pending network work. */
@Service(Service.Level.PROJECT)
internal class IdeSelectionDeliveryService(project: Project) : Disposable {
    // Keep CoroutineScope off the platform constructor boundary: this plugin
    // bundles coroutines and supports IDEs with a separate platform classloader.
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val alarm = Alarm(Alarm.ThreadToUse.SWING_THREAD, this)
    val delivery = IdeSelectionDispatcher.createDeliveryQueue(project, scope)

    override fun dispose() {
        delivery.dispose()
        scope.cancel()
    }
}
