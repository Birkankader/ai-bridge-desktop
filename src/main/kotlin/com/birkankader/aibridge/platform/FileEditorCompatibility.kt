package com.birkankader.aibridge.platform

import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.vfs.VirtualFile

private val requestOpenFileMethod = try {
    FileEditorManager::class.java.getMethod("requestOpenFile", VirtualFile::class.java)
} catch (_: NoSuchMethodException) {
    null
}

/** Called on the EDT. Retain non-blocking tab opening on newer IDEs. */
internal fun openFileCompatible(manager: FileEditorManager, file: VirtualFile) {
    val requestOpenFile = requestOpenFileMethod
    if (requestOpenFile != null) {
        requestOpenFile.invoke(manager, file)
    } else {
        // The 2023 platform only exposes synchronous editor creation.
        manager.openFile(file, true)
    }
}
