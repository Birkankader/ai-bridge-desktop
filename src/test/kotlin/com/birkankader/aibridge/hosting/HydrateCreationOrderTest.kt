package com.birkankader.aibridge.hosting

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class HydrateCreationOrderTest {
    @Test fun `twenty restored tabs only seed the active tab first`() {
        val tabs = (1..20).map { "tab-$it" }
        val order = ChatHostRouter.planHydrateCreationOrder(tabs, "tab-7")
        assertEquals("tab-7", order.first())
        val inserted = mutableListOf<String>()
        order.forEach { inserted.add(minOf(tabs.indexOf(it), inserted.size), it) }
        assertEquals(tabs, inserted)
        assertEquals(tabs.size, order.distinct().size)
    }
    @Test fun `missing active tab uses last saved tab without duplicates`() {
        assertEquals(listOf("b", "a"), ChatHostRouter.planHydrateCreationOrder(listOf("a", "b"), "gone"))
        assertEquals(listOf("a"), ChatHostRouter.planHydrateCreationOrder(listOf("a"), null))
        assertEquals(emptyList<String>(), ChatHostRouter.planHydrateCreationOrder(emptyList(), null))
    }
}
