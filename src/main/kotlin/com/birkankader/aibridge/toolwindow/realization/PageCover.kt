package com.birkankader.aibridge.toolwindow.realization

import java.awt.Graphics
import javax.swing.JComponent

/**
 * The loading message kept over the browser from the first page load until the page
 * has drawn.
 *
 * The browser has to be in the panel for its page to load, so the placeholder label
 * leaves the layout at load time. Before the page draws, the browser shows nothing
 * but its background: on a cold start that blank lasts while Chromium starts up and
 * the page loads, often seconds. The panel paints the message over its children
 * instead (see `ClaudeCodePanel.paintChildren`) until the page reports its first
 * frame, or [FALLBACK_AFTER_LOAD_MS] after the load ends without one.
 *
 * Only an off-screen browser can be covered: Swing paints it like any component. A
 * windowed browser is a native window that nothing Swing draws can go over; there
 * the page's own placeholder in webview/index.html is what shows, once the page
 * has arrived.
 *
 * Also times the load for the `Chat startup: phase=page-load|first-paint` lines,
 * which a windowed browser logs too. EDT only.
 */
internal class PageCover(private val nanoTime: () -> Long = System::nanoTime) {

    /** Whether the message is painted over the browser. */
    var isShown: Boolean = false
        private set

    /** Counts loads, so a fallback scheduled for one load cannot uncover the next. */
    var load: Int = 0
        private set

    private var loadStartedNanos: Long? = null
    private var loadEndReported = false

    /** A first page load starts. Covered when [canCover]: an off-screen browser. */
    fun start(canCover: Boolean) {
        load += 1
        loadStartedNanos = nanoTime()
        loadEndReported = false
        isShown = canCover
    }

    /** The page finished loading: the ms since the load started, once per load. */
    fun loadEnded(): Long? {
        val started = loadStartedNanos ?: return null
        if (loadEndReported) return null
        loadEndReported = true
        return elapsedMs(started)
    }

    /** The page has drawn: uncover, and the ms since the load started, once per load. */
    fun painted(): Long? {
        isShown = false
        val started = loadStartedNanos ?: return null
        loadStartedNanos = null
        return elapsedMs(started)
    }

    /**
     * Uncover without a paint report: the page did not report one in time, or the
     * panel shows something else now. With [ofLoad], only if no load started since.
     */
    fun hide(ofLoad: Int? = null) {
        if (ofLoad == null || ofLoad == load) isShown = false
    }

    /** Paint [label] over everything [panel]'s children drew, on the panel's background. */
    fun paint(g: Graphics, panel: JComponent, label: JComponent) {
        g.color = panel.background
        g.fillRect(0, 0, panel.width, panel.height)
        label.setBounds(0, 0, panel.width, panel.height)
        val labelGraphics = g.create()
        try {
            label.paint(labelGraphics)
        } finally {
            labelGraphics.dispose()
        }
    }

    private fun elapsedMs(startedNanos: Long): Long = (nanoTime() - startedNanos) / 1_000_000

    companion object {
        /** How long after the load ends the cover waits for the page's paint report. */
        const val FALLBACK_AFTER_LOAD_MS = 3_000L
    }
}

/**
 * Reports `painted` through the streaming-state channel once the app has rendered
 * into `#root` and that frame has been produced: two animation frames after it, the
 * same wait the repaint reporter uses. Injected after the streaming bridge, on load.
 *
 * `#root` starts out holding the page's own "Loading chat..." placeholder
 * ([BOOT_PLACEHOLDER_ID] in webview/index.html), which React's first render
 * replaces. The cover stays until then: lifting it onto the same text drawn in
 * another font would only make it jump.
 *
 * A hidden page runs no animation frames and so reports nothing; it is not on screen
 * either, and the cover's own fallback takes it down.
 */
internal fun firstPaintReportScript(): String = """
    (function() {
        if (window.__firstPaintReportInstalled) return;
        window.__firstPaintReportInstalled = true;

        var deadline = Date.now() + 10000;
        function report() {
            if (window.__notifyStreamingState) window.__notifyStreamingState('painted');
        }
        function waitForApp() {
            var root = document.getElementById('root');
            var placeholder = document.getElementById('$BOOT_PLACEHOLDER_ID');
            if (root && root.childElementCount > 0 && !placeholder) {
                requestAnimationFrame(function() { requestAnimationFrame(report); });
            } else if (Date.now() < deadline) {
                requestAnimationFrame(waitForApp);
            }
        }
        waitForApp();
    })();
""".trimIndent()

/** The id of the page's boot placeholder in webview/index.html. */
internal const val BOOT_PLACEHOLDER_ID = "boot-loading"
