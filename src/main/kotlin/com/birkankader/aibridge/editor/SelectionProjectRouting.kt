package com.birkankader.aibridge.editor

/** The application-wide editor multicaster must route only to the owning project. */
internal fun belongsToSelectionProject(project: Any, editorProject: Any?): Boolean = project === editorProject
