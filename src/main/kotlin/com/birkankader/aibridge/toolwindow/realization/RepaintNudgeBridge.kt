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

        // Sends and scrolls come in runs (streaming auto-scroll, a wheel spin). Each
        // report costs a full-frame copy into Swing, so a run reports once it pauses,
        // or once a second while it keeps going. Same values as SettledRequest.kt.
        var QUIET_MS = ${SettledRequest.QUIET_MS}, MAX_WAIT_MS = ${SettledRequest.MAX_WAIT_MS};
        var firstActivity = 0, lastActivity = 0, settleTimer = null;
        function settle() {
            settleTimer = null;
            var now = Date.now();
            var quietLeft = QUIET_MS - (now - lastActivity);
            var maxWaitLeft = MAX_WAIT_MS - (now - firstActivity);
            if (quietLeft <= 0 || maxWaitLeft <= 0) {
                report();
                return;
            }
            settleTimer = setTimeout(settle, Math.min(quietLeft, maxWaitLeft));
        }
        function activity() {
            if (document.hidden) return;
            var now = Date.now();
            lastActivity = now;
            if (settleTimer === null) {
                firstActivity = now;
                settleTimer = setTimeout(settle, QUIET_MS);
            }
        }

        var send = WebSocket.prototype.send;
        WebSocket.prototype.send = function() {
            var result = send.apply(this, arguments);
            // Diagnostics use /logs and do not change chat presentation. Only
            // successful application sends need a fresh frame after rendering.
            try {
                if (new URL(this.url, window.location.href).pathname === '/ws') activity();
            } catch (e) {}
            return result;
        };
        window.addEventListener('scroll', activity, { passive: true, capture: true });
        // Coming back into view the page re-renders what it paused while hidden;
        // ask for one more full frame once that render has painted.
        window.addEventListener('ai-bridge-panel-visibility', report);
        document.addEventListener('visibilitychange', report);
        window.addEventListener('resize', report);
        window.addEventListener('focus', report);
    })();
""".trimIndent()
