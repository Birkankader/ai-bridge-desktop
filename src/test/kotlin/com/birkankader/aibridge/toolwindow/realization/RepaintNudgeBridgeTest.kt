package com.birkankader.aibridge.toolwindow.realization

import com.birkankader.aibridge.bridge.BoundedProcessRunner
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.jupiter.api.Assertions.*
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.file.Path
import kotlin.io.path.writeText

class RepaintNudgeBridgeTest {
    @TempDir
    lateinit var temp: Path

    @Test
    fun `actual injected JavaScript ignores logs settles runs and preserves sends`() {
        val fixture = temp.resolve("repaint-fixture.cjs")
        fixture.writeText("""
            const assert = require('node:assert/strict');
            const vm = require('node:vm');
            const source = ${Json.encodeToString(repaintNudgeBridgeScript())};
            let frames = [], reports = 0, sends = 0, scroll, now = 0, timers = [];
            const windowHandlers = {}, documentHandlers = {};
            const document = {
                hidden: false,
                addEventListener(event, handler) { documentHandlers[event] = handler; },
            };
            class WebSocket {
                constructor(url) { this.url = url; }
                send(value) { if (value === 'fail') throw Error('closed'); sends++; return 'sent'; }
            }
            const window = {
                location: { href: 'http://localhost:12345/' },
                __notifyStreamingState(state) { assert.equal(state, 'repaint'); reports++; },
                addEventListener(event, handler) {
                    windowHandlers[event] = handler;
                    if (event === 'scroll') scroll = handler;
                }
            };
            const setTimeout = (fn, ms) => { const t = { due: now + ms, fn }; timers.push(t); return t; };
            const advance = (ms) => {
                const target = now + ms;
                for (;;) {
                    timers.sort((a, b) => a.due - b.due);
                    if (!timers.length || timers[0].due > target) break;
                    const next = timers.shift();
                    now = next.due;
                    next.fn();
                }
                now = target;
            };
            const context = {
                window, document, WebSocket, URL, setTimeout, Date: { now: () => now },
                requestAnimationFrame(fn) { frames.push(fn); },
            };
            const frame = () => { const current = frames; frames = []; current.forEach(fn => fn()); };
            vm.runInNewContext(source, context);
            const installedSend = WebSocket.prototype.send;
            vm.runInNewContext(source, context);
            assert.equal(WebSocket.prototype.send, installedSend, 'installation must be idempotent');
            const logs = new WebSocket('ws://localhost:12345/logs');
            for (let i = 0; i < 10000; i++) assert.equal(logs.send('log'), 'sent');
            assert.equal(timers.length + frames.length, 0, 'diagnostic sends cannot request browser repaint');
            const app = new WebSocket('ws://localhost:12345/ws?panel=x');
            for (let i = 0; i < 10000; i++) assert.equal(app.send('hello'), 'sent');
            assert.equal(sends, 20000, 'every original payload must still be sent once');
            assert.equal(timers.length, 1, 'a burst of sends arms one settle timer');
            advance(149); assert.equal(frames.length, 0, 'nothing is reported before the burst pauses');
            advance(1); assert.equal(frames.length, 1);
            frame(); assert.equal(reports, 0);
            frame(); assert.equal(reports, 1); assert.equal(frames.length, 0);
            for (let i = 0; i < 20; i++) { frame(); advance(100); }
            assert.equal(reports, 1, 'nudge must not form a self-triggering loop');
            // Three seconds of uninterrupted scrolling (streaming auto-scroll) report once a
            // second, not on every other frame.
            for (let i = 0; i < 300; i++) { scroll(); advance(10); frame(); frame(); }
            assert.equal(reports, 4, 'continuous scrolling reports once per second');
            assert.equal(timers.length, 0);
            scroll(); advance(150); frame(); frame(); assert.equal(reports, 5, 'a single scroll still reports');
            assert.throws(() => app.send('fail'), /closed/);
            assert.equal(timers.length, 0, 'failed sends preserve exception without redraw');
            document.hidden = true;
            app.send('hidden'); scroll(); assert.equal(timers.length, 0, 'a hidden page arms nothing');
            document.hidden = false;
            app.send('hide-before-settle'); document.hidden = true;
            advance(150); frame(); frame(); assert.equal(reports, 5);
            document.hidden = false;
            // Returning to view, resizing and refocusing each ask for a painted frame at once.
            for (const event of ['ai-bridge-panel-visibility', 'resize', 'focus']) {
                assert.equal(typeof windowHandlers[event], 'function', event + ' must be observed');
            }
            assert.equal(typeof documentHandlers.visibilitychange, 'function');
            windowHandlers['ai-bridge-panel-visibility'](); windowHandlers.resize(); documentHandlers.visibilitychange();
            assert.equal(frames.length, 1, 'show events coalesce into one pending frame');
            frame(); frame(); assert.equal(reports, 6);
            document.hidden = true;
            documentHandlers.visibilitychange(); assert.equal(frames.length, 0, 'a hidden page asks for nothing');
            document.hidden = false;
            console.log('repaint bridge: 20000 sends preserved; log filtering, settled runs, scroll, visibility and no feedback loop passed');
        """.trimIndent())
        val result = BoundedProcessRunner.run(
            ProcessBuilder("node", fixture.toString()).redirectErrorStream(true),
            timeoutMillis = 5000,
        )
        assertNotNull(result, "Node JavaScript fixture must finish within its time limit")
        assertEquals(0, result!!.exitCode, result.output)
        assertTrue(result.output.contains("20000 sends preserved"), result.output)
    }
}
