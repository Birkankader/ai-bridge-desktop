package com.birkankader.aibridge.toolwindow.realization

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.awt.BorderLayout
import java.awt.Color
import java.awt.Graphics
import java.awt.image.BufferedImage
import java.io.File
import javax.swing.JComponent
import javax.swing.JLabel
import javax.swing.JPanel

class PageCoverTest {

    private var nowNanos = 0L
    private val cover = PageCover(nanoTime = { nowNanos })

    private fun advanceMs(ms: Long) {
        nowNanos += ms * 1_000_000
    }

    @Test
    fun `covers an off-screen browser and leaves a windowed one alone`() {
        cover.start(canCover = true)
        assertTrue(cover.isShown)

        cover.start(canCover = false)
        assertFalse(cover.isShown)
    }

    @Test
    fun `reports the load end once per load`() {
        cover.start(canCover = true)
        advanceMs(650)

        assertEquals(650L, cover.loadEnded())
        assertNull(cover.loadEnded())
        // Still covered: the load ending is not the page drawing.
        assertTrue(cover.isShown)
    }

    @Test
    fun `uncovers on the paint report and times it once`() {
        cover.start(canCover = true)
        advanceMs(900)

        assertEquals(900L, cover.painted())
        assertFalse(cover.isShown)
        assertNull(cover.painted())
    }

    @Test
    fun `reports nothing before a load starts`() {
        assertNull(cover.loadEnded())
        assertNull(cover.painted())
        assertFalse(cover.isShown)
    }

    @Test
    fun `times a windowed page too`() {
        cover.start(canCover = false)
        advanceMs(400)
        assertEquals(400L, cover.loadEnded())
        advanceMs(100)
        assertEquals(500L, cover.painted())
    }

    @Test
    fun `a paint after the fallback uncovered the page is still timed`() {
        cover.start(canCover = true)
        cover.hide(cover.load)
        advanceMs(4_000)

        assertEquals(4_000L, cover.painted())
    }

    @Test
    fun `a fallback for an earlier load leaves a later load covered`() {
        cover.start(canCover = true)
        val first = cover.load
        cover.start(canCover = true)

        cover.hide(first)
        assertTrue(cover.isShown)

        cover.hide(cover.load)
        assertFalse(cover.isShown)
    }

    @Test
    fun `hide without a load uncovers whatever is shown`() {
        cover.start(canCover = true)
        cover.hide()
        assertFalse(cover.isShown)
    }

    @Test
    fun `paints the label over what the panel's children drew`() {
        val label = JLabel("Loading chat...")
        val panel = object : JPanel(BorderLayout()) {
            override fun paintChildren(g: Graphics) {
                super.paintChildren(g)
                if (cover.isShown) cover.paint(g, this, label)
            }
        }
        panel.background = Color.BLUE
        panel.add(SolidComponent(Color.RED), BorderLayout.CENTER)
        panel.setSize(300, 120)
        panel.doLayout()

        cover.start(canCover = true)
        val covered = render(panel)
        // The corner, away from the text: the panel's background, not the child's red.
        assertEquals(Color.BLUE.rgb, covered.getRGB(3, 3))
        assertTrue(hasPixelOtherThan(covered, Color.BLUE.rgb), "the label's text is painted")

        cover.painted()
        assertEquals(Color.RED.rgb, render(panel).getRGB(3, 3))
    }

    @Test
    fun `the paint report waits for the placeholder the page really starts with`() {
        // Gradle runs tests in the project directory.
        val page = File("webview/index.html")
        assertTrue(page.isFile, "webview/index.html is where the test expects it")

        assertTrue(
            page.readText().contains("<div id=\"root\"><div id=\"$BOOT_PLACEHOLDER_ID\""),
            "index.html opens #root with the placeholder",
        )
        assertTrue(firstPaintReportScript().contains("document.getElementById('$BOOT_PLACEHOLDER_ID')"))
    }

    private class SolidComponent(private val color: Color) : JComponent() {
        override fun paintComponent(g: Graphics) {
            g.color = color
            g.fillRect(0, 0, width, height)
        }
    }

    private fun render(panel: JPanel): BufferedImage {
        val image = BufferedImage(panel.width, panel.height, BufferedImage.TYPE_INT_RGB)
        val g = image.createGraphics()
        try {
            panel.paint(g)
        } finally {
            g.dispose()
        }
        return image
    }

    private fun hasPixelOtherThan(image: BufferedImage, rgb: Int): Boolean =
        (0 until image.width).any { x -> (0 until image.height).any { y -> image.getRGB(x, y) != rgb } }
}
