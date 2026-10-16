package com.birkankader.aibridge.toolwindow.realization

/** The actual OSR page hook, kept separate so it can run in a JavaScript fixture. */
internal fun repaintNudgeBridgeScript(): String = """
    (function() {
        if (window.__repaintNudgeInstalled) return;
        window.__repaintNudgeInstalled = true;

        var pending = false;
        function report() {
            if (pending || document.hidden) return;
            pending = true;
            requestAnimationFrame(function() {
                requestAnimationFrame(function() {
                    pending = false;
                    if (!document.hidden && window.__notifyStreamingState) {
                        window.__notifyStreamingState('repaint');
                    }
                });
            });
        }

        var send = WebSocket.prototype.send;
        WebSocket.prototype.send = function() {
            var result = send.apply(this, arguments);
            // Diagnostics use /logs and do not change chat presentation. Only
            // successful application sends need a fresh frame after rendering.
            try {
                if (new URL(this.url, window.location.href).pathname === '/ws') report();
            } catch (e) {}
            return result;
        };
        window.addEventListener('scroll', report, { passive: true, capture: true });
        // Coming back into view the page re-renders what it paused while hidden;
        // ask for one more full frame once that render has painted.
        window.addEventListener('ai-bridge-panel-visibility', report);
        document.addEventListener('visibilitychange', report);
        window.addEventListener('resize', report);
        window.addEventListener('focus', report);
    })();
""".trimIndent()
