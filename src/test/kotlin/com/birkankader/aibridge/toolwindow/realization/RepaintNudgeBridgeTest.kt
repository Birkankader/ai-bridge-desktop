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
    fun `actual injected JavaScript ignores logs coalesces bursts and preserves sends`() {
        val fixture = temp.resolve("repaint-fixture.cjs")
        fixture.writeText("""
            const assert = require('node:assert/strict');
            const vm = require('node:vm');
            const source = ${Json.encodeToString(repaintNudgeBridgeScript())};
            let frames = [], reports = 0, sends = 0, scroll;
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
            const context = { window, document, WebSocket, URL, requestAnimationFrame(fn) { frames.push(fn); } };
            const frame = () => { const current = frames; frames = []; current.forEach(fn => fn()); };
            vm.runInNewContext(source, context);
            const installedSend = WebSocket.prototype.send;
            vm.runInNewContext(source, context);
            assert.equal(WebSocket.prototype.send, installedSend, 'installation must be idempotent');
            const logs = new WebSocket('ws://localhost:12345/logs');
            for (let i = 0; i < 10000; i++) assert.equal(logs.send('log'), 'sent');
            assert.equal(frames.length, 0, 'diagnostic sends cannot request browser repaint');
            const app = new WebSocket('ws://localhost:12345/ws?panel=x');
            for (let i = 0; i < 10000; i++) assert.equal(app.send('hello'), 'sent');
            assert.equal(sends, 20000, 'every original payload must still be sent once');
            assert.equal(frames.length, 1);
            frame(); assert.equal(reports, 0);
            frame(); assert.equal(reports, 1); assert.equal(frames.length, 0);
            for (let i = 0; i < 20; i++) frame();
            assert.equal(reports, 1, 'nudge must not form a self-triggering loop');
            for (let i = 0; i < 10000; i++) scroll();
            assert.equal(frames.length, 1);
            frame(); frame(); assert.equal(reports, 2);
            assert.throws(() => app.send('fail'), /closed/);
            assert.equal(frames.length, 0, 'failed sends preserve exception without redraw');
            document.hidden = true;
            app.send('hidden'); scroll(); assert.equal(frames.length, 0);
            document.hidden = false;
            app.send('hide-before-frame'); document.hidden = true;
            frame(); frame(); assert.equal(reports, 2);
            document.hidden = false;
            scroll(); frame(); frame(); assert.equal(reports, 3);
            // Returning to view, resizing and refocusing each ask for a painted frame.
            for (const event of ['ai-bridge-panel-visibility', 'resize', 'focus']) {
                assert.equal(typeof windowHandlers[event], 'function', event + ' must be observed');
            }
            assert.equal(typeof documentHandlers.visibilitychange, 'function');
            windowHandlers['ai-bridge-panel-visibility'](); windowHandlers.resize(); documentHandlers.visibilitychange();
            assert.equal(frames.length, 1, 'show events coalesce into one pending frame');
            frame(); frame(); assert.equal(reports, 4);
            document.hidden = true;
            documentHandlers.visibilitychange(); assert.equal(frames.length, 0, 'a hidden page asks for nothing');
            document.hidden = false;
            console.log('repaint bridge: 20000 sends preserved; log filtering, burst coalescing, scroll, visibility and no feedback loop passed');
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
