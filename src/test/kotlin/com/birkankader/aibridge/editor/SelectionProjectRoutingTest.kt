package com.birkankader.aibridge.editor

import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test

class SelectionProjectRoutingTest {
    @Test
    fun `global selection event reaches only its owning project`() {
        val firstProject = Any()
        val secondProject = Any()
        val recipients = listOf(firstProject, secondProject).filter {
            belongsToSelectionProject(it, firstProject)
        }
        assertEquals(listOf(firstProject), recipients)
        assertFalse(belongsToSelectionProject(firstProject, null))
    }
}
