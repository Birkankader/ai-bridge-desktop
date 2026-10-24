// Actual sandbox JCEF via its opt-in loopback DevTools port. No new browser.
// Run only through build.sh ide-bench --pid N --debug-port N --output file.json.
import {createRequire} from 'node:module';
import {randomUUID} from 'node:crypto';
import {readFile, writeFile, mkdir} from 'node:fs/promises';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {cpus, totalmem} from 'node:os';
import {setTimeout as delay} from 'node:timers/promises';
import {startFixture} from './jcef-conversation-fixture.mjs';
import {createJcefResourceSampler, verifyJcefDebugPort} from './jcef-resource-sampler.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const {WebSocket} = createRequire(resolve(root, 'backend/package.json'))('ws');
const args = process.argv.slice(2);
function option(key, fallback) { const i = args.indexOf(key); return i < 0 ? fallback : args[i + 1]; }
const pid = Number(option('--pid'));
const port = Number(option('--debug-port', '9229'));
if (!Number.isInteger(pid) || pid <= 0 || !Number.isInteger(port) || port < 1024 || port > 65535) throw new Error('Explicit sandbox --pid and valid --debug-port required');
const output = resolve(option('--output', 'docs/performance/jcef-local.json'));
const sizes = option('--entries', '100,1000,10000').split(',').map(Number);
if (sizes.some(size => ![100, 1000, 10000].includes(size))) throw new Error('entries must be 100,1000,10000');
const inspectOnly = args.includes('--inspect');
const profiling = args.includes('--profile');
const startupHosts = args.includes('--startup-hosts');
const fixtureHost = option('--fixture-host', '127.0.0.1');
if (!['localhost', '127.0.0.1'].includes(fixtureHost)) throw new Error('--fixture-host must be localhost or 127.0.0.1');
const memoryDiagnostics = args.includes('--memory-diagnostics');
const backendUrl = option('--backend-url');
if (backendUrl && !/^http:\/\/(localhost|127\.0\.0\.1):\d+\//.test(backendUrl)) throw new Error('--backend-url must be the sandbox backend loopback URL');
if (startupHosts && (inspectOnly || profiling)) throw new Error('--startup-hosts is separate from --inspect and --profile');
if (startupHosts && !backendUrl) throw new Error('--startup-hosts requires --backend-url to restore the real sandbox backend');
if (memoryDiagnostics && (startupHosts || inspectOnly)) throw new Error('--memory-diagnostics requires a conversation scenario');
const report = {timestamp: new Date().toISOString(), platform: process.platform, node: process.version,
  cpu: cpus()[0]?.model, totalMemoryBytes: totalmem(), pid, debugPort: port, profiling,
  scope: 'Real Windows IDE/JCEF, synthetic conversation over loopback WS; no provider calls. Resource totals are sums of working sets, not unique physical RAM.',
  mode: startupHosts ? 'startup-hosts' : inspectOnly ? 'inspect' : 'conversation',
  scenarios: [], resources: [], errors: []};
if (memoryDiagnostics) report.memoryDiagnostics = {
  diagnosticOnly: true,
  scope: 'Extra phases after each completed scroll: 15 seconds without forced GC, then HeapProfiler.collectGarbage and 2 seconds of settling. Not normal application performance.',
  resourceSummary: 'The all summary includes these extra samples; use the unchanged load/idle/stream/scroll phase summaries for performance comparisons.',
};
let connection, fixture, sampler, startupNetwork, initScriptId, navigatedToFixture = false;
async function save() { await mkdir(dirname(output), {recursive: true}); await writeFile(output, JSON.stringify(report, null, 2) + '\n'); }
function connect(url) {
  const socket = new WebSocket(url);
  let seq = 0;
  const pending = new Map();
  socket.on('message', raw => {
    const data = JSON.parse(String(raw));
    if (data.id) {
      const item = pending.get(data.id);
      if (!item) return;
      pending.delete(data.id); clearTimeout(item.timer);
      if (data.error) item.reject(new Error(JSON.stringify(data.error))); else item.resolve(data.result);
    } else if (data.method === 'Runtime.exceptionThrown') report.errors.push(data.params.exceptionDetails.text);
    else if (startupNetwork && data.method === 'Network.responseReceived' && data.params.type === 'Document') {
      const response = data.params.response;
      const url = new URL(response.url);
      if (url.origin === startupNetwork.origin && url.pathname === '/sessions/new') {
        // Keep connection evidence without recording pairing codes or headers.
        startupNetwork.responses.push({url: url.origin + url.pathname, protocol: response.protocol,
          remoteIPAddress: response.remoteIPAddress, remotePort: response.remotePort,
          connectionId: response.connectionId, connectionReused: response.connectionReused,
          fromDiskCache: response.fromDiskCache ?? false, fromServiceWorker: response.fromServiceWorker ?? false,
          timing: response.timing});
      }
    }
  });
  socket.on('close', () => { for (const item of pending.values()) { clearTimeout(item.timer); item.reject(new Error('JCEF connection closed')); } pending.clear(); });
  return new Promise((ready, reject) => {
    socket.once('error', reject);
    socket.once('open', () => ready({
      send(method, params = {}) { return new Promise((resolveRequest, rejectRequest) => {
        const id = ++seq;
        const timer = setTimeout(() => { pending.delete(id); rejectRequest(new Error(`CDP timeout: ${method}`)); }, 90_000);
        pending.set(id, {resolve: resolveRequest, reject: rejectRequest, timer});
        socket.send(JSON.stringify({id, method, params}));
      }); },
      // Owns only this optional DevTools connection, not the JCEF process.
      close() { socket.terminate(); },
    }));
  });
}
async function evaluate(expression) {
  const result = await connection.send('Runtime.evaluate', {expression, awaitPromise: true, returnByValue: true});
  if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
  return result.result.value;
}
async function until(expression, timeout = 60_000) {
  const start = performance.now();
  while (performance.now() - start < timeout) {
    try { if (await evaluate(expression)) return; } catch { /* Navigation replaces the context. */ }
    await delay(100);
  }
  throw new Error(`JCEF condition timed out: ${expression.slice(0, 160)}`);
}
async function sample(phase) { const row = await sampler.collect({phase}); report.resources.push(row); return row; }
async function phaseWork(phase, work) {
  await sampler.refreshMetadata();
  await sample(phase);
  let finished = false;
  const stopPolling = new AbortController();
  const polling = (async () => { while (!finished) {
    try { await delay(1000, undefined, {signal:stopPolling.signal}); }
    catch (error) { if (error.name === 'AbortError') break; throw error; }
    if (!finished) await sample(phase);
  } })();
  try { return await work(); }
  finally { finished = true; stopPolling.abort(); await polling; await sample(phase); }
}
const initScript = `(() => {
  if (window.__jcefBench) return;
  const bench = window.__jcefBench = {frames: [], longTasks: [], editableMs: null, firstFrameMs: null,phaseStartMs:0};
  let previous, frame, observer;
  bench.dispose=()=>{cancelAnimationFrame(frame);observer?.disconnect();};
  bench.reset=()=>{bench.frames=[];bench.longTasks=[];previous=undefined;bench.phaseStartMs=performance.now();};
  const tick = now => {
    if (bench.firstFrameMs === null) bench.firstFrameMs = now;
    if (previous !== undefined && bench.frames.length < 10000) bench.frames.push(now - previous);
    previous = now;
    if (bench.editableMs === null && document.querySelector('[role="textbox"][contenteditable]:not([contenteditable="false"])')) bench.editableMs = now;
    frame=requestAnimationFrame(tick);
  };
  frame=requestAnimationFrame(tick);
  try { observer=new PerformanceObserver(list => {
    for (const e of list.getEntries()) if (e.startTime>=bench.phaseStartMs && bench.longTasks.length < 1000) bench.longTasks.push({startMs:e.startTime,durationMs:e.duration});
  }); observer.observe({type:'longtask',buffered:true}); } catch {}
})();`;
async function uiSnapshot() {
  return evaluate(`(() => {
    const b = window.__jcefBench;
    const frames = [...(b?.frames ?? [])].sort((a,b)=>a-b);
    const messages = [...document.querySelectorAll('[data-message-uuid]')];
    return {nowMs:performance.now(), visibility:document.visibilityState, width:innerWidth,height:innerHeight,
      userAgent:navigator.userAgent,jcef:window.__JCEF__===true,panelVisible:window.__AI_BRIDGE_PANEL_VISIBLE__??null,
      editableMs:b?.editableMs,frameCount:frames.length,frameP50Ms:frames[Math.ceil(frames.length*.5)-1]??null,
      frameP95Ms:frames[Math.ceil(frames.length*.95)-1]??null,frameMaxMs:frames.at(-1)??null,
      longTasks:b?.longTasks??[],longTaskTotalMs:(b?.longTasks??[]).reduce((sum,t)=>sum+t.durationMs,0),
      domNodes:document.querySelectorAll('*').length,messageElements:messages.length,
      suspendedMessages:document.querySelectorAll('[data-message-suspended="true"]').length,
      diagnostics:window.__aiBridgePerformance?.snapshot?.()??null,
      navigation:(()=>{const n=performance.getEntriesByType('navigation')[0]?.toJSON();if(n)n.name=new URL(n.name).origin+new URL(n.name).pathname;return n;})(),
      heap:performance.memory?{used:performance.memory.usedJSHeapSize,total:performance.memory.totalJSHeapSize}:null};
  })()`);
}
async function metrics() { return Object.fromEntries((await connection.send('Performance.getMetrics')).metrics.map(item => [item.name, item.value])); }

async function diagnoseMemory(size) {
  const diagnostic = {diagnosticOnly: true};
  const settlePhase = `memory-settle-${size}`;
  console.log(`JCEF: diagnostic memory settling for ${size} entries (15s, no forced GC)`);
  diagnostic.naturalSettle = await phaseWork(settlePhase, async () => {
    await delay(15_000);
    // Read precise CDP counters before the DOM/diagnostic snapshot allocates its
    // temporary arrays. performance.memory inside ui may be quantized/stale.
    return {phase:settlePhase,requestedWaitMs:15_000,cdpRawSinceNavigation:await metrics(),ui:await uiSnapshot()};
  });
  const gcStartedAt = performance.now();
  await connection.send('HeapProfiler.collectGarbage');
  diagnostic.garbageCollection = {method:'HeapProfiler.collectGarbage',forced:true,elapsedMs:performance.now()-gcStartedAt};
  const afterGcPhase = `memory-after-gc-${size}`;
  // Begin the native sampling phase only after collection, so its initial
  // working-set sample is not accidentally a pre-GC memory measurement.
  diagnostic.afterGc = await phaseWork(afterGcPhase, async () => {
    await delay(2000);
    return {phase:afterGcPhase,requestedWaitMs:2000,cdpRawSinceNavigation:await metrics(),ui:await uiSnapshot()};
  });
  return diagnostic;
}

async function compareStartupHosts() {
  const order = ['localhost', '127.0.0.1', '127.0.0.1', 'localhost', 'localhost', '127.0.0.1'];
  const dist = resolve(option('--dist', 'webview/dist'));
  const ports = new Set();
  report.startupHosts = {order, dist, trials: [],
    scope: 'Same live JCEF process and production assets; six distinct origins/ports with fresh synthetic pairing values; empty /sessions/new route. No IDE restart or provider calls.',
    limitation: 'This isolates the hostname effect with an IPv4-only listener. Final remote IP and connection timings do not expose failed address attempts, so they do not independently prove an IPv6 fallback mechanism. Renderer/JIT/OS caches are not reset.'};
  await connection.send('Network.enable');
  for (const [index, hostname] of order.entries()) {
    // The OS may reuse a recently closed ephemeral port. Reject repeats so no
    // trial can reuse an earlier origin's auth storage or HTTP connection pool.
    for (let attempt = 0; attempt < 20; attempt++) {
      fixture = await startFixture({dist, token: randomUUID(), pairCode: randomUUID()});
      if (!ports.has(fixture.port)) break;
      await fixture.shutdown(); fixture = undefined;
    }
    if (!fixture) throw new Error('Could not allocate a fresh fixture port for startup comparison.');
    ports.add(fixture.port);
    const url = new URL(fixture.url());
    url.hostname = hostname;
    url.pathname = '/sessions/new';
    const phase = `startup-${index + 1}-${hostname}`;
    const trial = {index: index + 1, hostname, origin: url.origin, phase};
    report.startupHosts.trials.push(trial);
    console.log(`JCEF: startup ${index + 1}/${order.length} via ${hostname}`);
    try {
      startupNetwork = {origin: url.origin, responses: []};
      trial.load = await phaseWork(phase, async () => {
        navigatedToFixture = true;
        await connection.send('Page.navigate', {url: url.href});
        // A ready mark from the preceding page must never satisfy this wait.
        await until(`location.origin === ${JSON.stringify(url.origin)} && location.pathname === '/sessions/new' && window.__aiBridgePerformance?.snapshot().milestones['send-ready'] !== undefined`);
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
        const ui = await uiSnapshot();
        if (!ui.jcef || ui.navigation?.name !== `${url.origin}/sessions/new`) throw new Error('Startup trial did not reach its expected JCEF fixture page.');
        const n = ui.navigation, m = ui.diagnostics.milestones;
        return {ui, cdpRawSinceNavigation: await metrics(), timings: {
          dnsMs: n.domainLookupEnd - n.domainLookupStart, connectMs: n.connectEnd - n.connectStart,
          responseWaitMs: n.responseStart - n.requestStart, navigationMs: n.duration,
          moduleReadyMs: m['module-ready'] ?? null, composerEditableMs: m['composer-editable'] ?? null,
          websocketConnectedMs: m['websocket-connected'] ?? null, sendReadyMs: m['send-ready'] ?? null,
          composerToWebsocketMs: m['websocket-connected'] !== undefined && m['composer-editable'] !== undefined
            ? m['websocket-connected'] - m['composer-editable'] : null,
        }};
      });
      trial.fixtureStats = fixture.stats();
    } finally {
      trial.documentConnections = startupNetwork?.responses ?? [];
      startupNetwork = undefined;
      await fixture.shutdown(); fixture = undefined;
      await save();
    }
  }
}

try {
  report.debugPortOwnership = await verifyJcefDebugPort({rootPid:pid,port});
  const targets = await fetch(`http://127.0.0.1:${port}/json/list`).then(res => res.json());
  const pages = targets.filter(target => target.type === 'page' && /^http:\/\/(localhost|127\.0\.0\.1):/.test(target.url));
  if (pages.length !== 1) throw new Error(`Expected exactly one sandbox webview, found ${pages.length}`);
  report.target = {id: pages[0].id, title: pages[0].title, origin: new URL(pages[0].url).origin};
  connection = await connect(pages[0].webSocketDebuggerUrl);
  await connection.send('Runtime.enable');
  await connection.send('Page.enable');
  await connection.send('Performance.enable');
  report.initialPage = await uiSnapshot();
  if (!report.initialPage.jcef) throw new Error('The selected page has no IDE-injected JCEF marker; refusing a non-JCEF measurement.');
  sampler = await createJcefResourceSampler({rootPid: pid});
  report.resourceScope = sampler.scope;
  if (inspectOnly) {
    await sample('inspect');
    report.bodyPreview = await evaluate('document.body.innerText.slice(0,1200)');
  } else {
    initScriptId = (await connection.send('Page.addScriptToEvaluateOnNewDocument', {source: initScript})).identifier;
    if (backendUrl) {
      await connection.send('Page.navigate', {url:backendUrl});
      await until(`location.origin === ${JSON.stringify(new URL(backendUrl).origin)} && window.__aiBridgePerformance?.snapshot().milestones['send-ready'] !== undefined`);
      // Keep fixture navigation history bounded. This does not guarantee that
      // JCEF releases previous renderers: compare RAM only across fresh IDE
      // processes with one identical fixture scenario per process.
      report.historyEntriesBeforeReset = (await connection.send('Page.getNavigationHistory')).entries.length;
      await connection.send('Page.resetNavigationHistory');
      report.historyEntriesAfterReset = (await connection.send('Page.getNavigationHistory')).entries.length;
    }
    await phaseWork('real-backend-idle', () => delay(5000));
    if (startupHosts) {
      await compareStartupHosts();
    } else {
    fixture = await startFixture({dist: resolve(option('--dist', 'webview/dist')), entryCount: sizes[0]});
    const fixtureUrl = new URL(fixture.url());
    fixtureUrl.hostname = fixtureHost;
    report.fixture = {origin:fixtureUrl.origin, hostname:fixtureUrl.hostname, sessionId:fixture.sessionId, sizes,
      lowResourceMode:true, pagination:false, streaming:{deltaCount:100,intervalMs:33}};
    for (const size of sizes) {
      await fixture.setHistory(size, {broadcast:false});
      const scenario = {entries:size}; report.scenarios.push(scenario);
      console.log(`JCEF: loading ${size} source entries`);
      if (profiling) { await connection.send('Profiler.enable'); await connection.send('Profiler.start'); }
      scenario.load = await phaseWork(`load-${size}`, async () => {
        navigatedToFixture = true;
        await connection.send('Page.navigate', {url:fixtureUrl.href});
        await until(`window.__aiBridgePerformance?.snapshot().milestones['history-committed'] !== undefined`);
        await until(`document.querySelector('[data-message-uuid="fixture-${size}-00000"]') !== null`);
        await until(`document.querySelector('[data-message-uuid="fixture-${size}-${String(size-1).padStart(5,'0')}"]') !== null`);
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
        const stats=fixture.stats();
        if(stats.loads.at(-1)?.sourceEntries !== size)throw new Error('The fixture did not deliver the full requested history.');
        return {ui:await uiSnapshot(),cdpRawSinceNavigation:await metrics(),delivery:stats.loads.at(-1)};
      });
      if (profiling) {
        const data = await connection.send('Profiler.stop');
        const path = output.replace(/\.json$/, `-load-${size}.cpuprofile`);
        await mkdir(dirname(path), {recursive:true}); await writeFile(path, JSON.stringify(data.profile)); scenario.loadProfile = path;
      }
      await save();
      await phaseWork(`idle-${size}`, () => delay(5000));
      console.log(`JCEF: streaming into ${size} entries`);
      if (profiling) await connection.send('Profiler.start');
      scenario.stream = await phaseWork(`stream-${size}`, async () => {
        await evaluate('window.__jcefBench.reset()');
        const before = await metrics();
        const streamed = await fixture.stream({deltaCount:100,intervalMs:33});
        await until(`Array.from(document.querySelectorAll('[data-message-uuid]')).at(-1)?.textContent.includes(${JSON.stringify(streamed.lastMarker)})`);
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
        const end = await metrics();
        return {sentCount:streamed.deltaCount,serverDurationMs:streamed.endedAtEpochMs-streamed.startedAtEpochMs,
          observedAtEpochMs:Date.now(),lastSentAtEpochMs:streamed.sent.at(-1).sentAtEpochMs,
          ui:await uiSnapshot(),cdpDelta:Object.fromEntries(['TaskDuration','ScriptDuration','LayoutDuration','RecalcStyleDuration','LayoutCount','RecalcStyleCount'].map(key=>[key,end[key]-before[key]]))};
      });
      if (profiling) {
        const data = await connection.send('Profiler.stop');
        const path = output.replace(/\.json$/, `-stream-${size}.cpuprofile`);
        await writeFile(path, JSON.stringify(data.profile)); scenario.streamProfile = path;
      }
      report.fixtureStats = fixture.stats();
      const scrollTarget = await evaluate(`(() => {
        let el=document.querySelector('[data-message-uuid]');
        while(el && !(el.scrollHeight>el.clientHeight && /auto|scroll/.test(getComputedStyle(el).overflowY)))el=el.parentElement;
        if(!el)return null;window.__jcefScroll=el;const r=el.getBoundingClientRect();
        return {x:Math.round(r.left+r.width/2),y:Math.round(r.top+r.height/2),top:el.scrollTop,height:el.scrollHeight,clientHeight:el.clientHeight};
      })()`);
      if (!scrollTarget) throw new Error('Fixture chat has no measurable scroll container.');
      scenario.scroll = await phaseWork(`scroll-${size}`, async () => {
        await evaluate('window.__jcefBench.reset()');
        const scrollBefore = await metrics();
        const positions=[];
        for (const deltaY of [-600,-600,-600,-600,-600,-600,-600,-600,600,600,600,600,600,600,600,600]) {
          await connection.send('Input.dispatchMouseEvent',{type:'mouseWheel',x:scrollTarget.x,y:scrollTarget.y,deltaX:0,deltaY});
          await delay(100);
          positions.push(await evaluate('window.__jcefScroll.scrollTop'));
        }
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))');
        const end = await metrics();
        if(Math.max(...positions)-Math.min(...positions)<100)throw new Error('The wheel sequence did not move the conversation.');
        return {start:scrollTarget,positions,end:await evaluate('({top:window.__jcefScroll.scrollTop,height:window.__jcefScroll.scrollHeight,clientHeight:window.__jcefScroll.clientHeight})'),
          ui:await uiSnapshot(),cdpDelta:Object.fromEntries(['TaskDuration','ScriptDuration','LayoutDuration','RecalcStyleDuration'].map(key=>[key,end[key]-scrollBefore[key]]))};
      });
      await save();
      if (memoryDiagnostics) {
        scenario.memoryDiagnostics = await diagnoseMemory(size);
        await save();
      }
    }
    }
  }
  report.resourceSummary = sampler.summary();
  report.completed = true;
} catch (error) {
  report.failure = error.stack ?? String(error); process.exitCode = 1; console.error(report.failure);
} finally {
  if (sampler) report.resourceSummary = sampler.summary();
  const cleanupError = (stage, error) => {
    (report.cleanupErrors ??= []).push({stage,error:error.message ?? String(error)});
    report.completed = false;
    process.exitCode = 1;
  };
  try {
    if (connection && initScriptId) {
      await connection.send('Page.removeScriptToEvaluateOnNewDocument', {identifier:initScriptId});
      await evaluate('window.__jcefBench?.dispose?.()');
    }
  } catch (error) { cleanupError('observers', error); }
  try {
    if (connection && navigatedToFixture && backendUrl) {
      await connection.send('Page.navigate', {url:backendUrl});
      await until(`location.origin === ${JSON.stringify(new URL(backendUrl).origin)} && window.__JCEF__ === true && window.__aiBridgePerformance?.snapshot().milestones['send-ready'] !== undefined`);
      await connection.send('Page.resetNavigationHistory');
      report.backendRestore = {origin: new URL(backendUrl).origin, status: 'send-ready'};
    }
  } catch (error) {
    report.backendRestore = {status: 'failed', error: error.message ?? String(error)};
    cleanupError('restore', error);
  } finally { connection?.close(); }
  try { await fixture?.shutdown(); } catch (error) { cleanupError('fixture', error); }
  await save();
}
if (report.completed) console.log(JSON.stringify({output,completed:true,
  ...(startupHosts ? {startupHosts:report.startupHosts.trials.map(row=>({hostname:row.hostname,...row.load.timings}))} : {}),
  scenarios:report.scenarios.map(row=>({entries:row.entries,loadMs:row.load.ui.diagnostics?.milestones['history-committed'],streamTaskSeconds:row.stream.cdpDelta.TaskDuration,frameP95Ms:row.stream.ui.frameP95Ms}))},null,2));
else if (report.cleanupErrors) console.error(JSON.stringify(report.cleanupErrors));
