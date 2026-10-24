import {test} from 'node:test';
import assert from 'node:assert/strict';
import {selectIdeTree, summarizeResourceSamples, verifyPortOwnership} from './jcef-resource-sampler.mjs';

const sample = (phase, rss, cpu, intervalMs = cpu === null ? null : 1000) => ({phase, samplingElapsedMs: 5, intervalMs,
  groups: Object.fromEntries(['total', 'ide', 'jcef', 'backend', 'cli', 'fsnotifier', 'other'].map(group => [group,
    {workingSetSumBytes: rss, cpuPercentOneCore: cpu, cpuDeltaSeconds: cpu === null ? null : cpu * intervalMs / 100_000, processCount: 3}]))});

test('IDE scope excludes unrelated roots and stale parent PID links', () => {
  const rows = [
    {pid: 10, ppid: 1, identity: '100'},
    {pid: 11, ppid: 10, identity: '110'},
    {pid: 12, ppid: 11, identity: '120'},
    {pid: 20, ppid: 1, identity: '200'},
    {pid: 30, ppid: 10, identity: '90'},
    {pid: 31, ppid: 30, identity: '95'},
  ];
  assert.deepEqual(selectIdeTree(10, rows).map(row => row.pid).sort(), [10, 11, 12]);
});

test('unreadable process counters preserve topology without invented values', () => {
  const rows = [{pid: 10, ppid: 1, identity: '100'}, {pid: 11, ppid: 10, identity: null, rssBytes: null, cpuSeconds: null}];
  assert.deepEqual(selectIdeTree(10, rows), rows);
});

test('cycles terminate and a missing IDE does not include orphaned descendants', () => {
  const rows = [{pid: 10, ppid: 11}, {pid: 11, ppid: 10}];
  assert.equal(selectIdeTree(10, rows).length, 2);
  assert.deepEqual(selectIdeTree(20, rows), []);
  assert.deepEqual(selectIdeTree(1, [{pid: 2, ppid: 1}]), []);
});

test('phase summaries retain null coverage and separate warm-up from valid CPU rates', () => {
  const summary = summarizeResourceSamples([sample('idle', 100, null), sample('idle', 120, 25), sample('stream', 200, null), sample('stream', 220, 150)]);
  assert.equal(summary.phases.idle.groups.total.cpuPercentOneCore.measured, 1);
  assert.equal(summary.phases.idle.groups.total.cpuPercentOneCore.missing, 1);
  assert.equal(summary.phases.idle.groups.total.cpuPercentOneCore.timeWeightedMean, 25);
  assert.equal(summary.phases.idle.groups.total.cpuPercentOneCore.measuredIntervalMs, 1000);
  assert.equal(summary.phases.idle.groups.total.cpuPercentOneCore.missingIntervalMs, 0);
  assert.equal(summary.phases.idle.groups.total.workingSetSumBytes.mean, 110);
  assert.equal(summary.phases.stream.groups.total.cpuPercentOneCore.mean, 150);
  assert.equal(summary.all.samples, 4);
});

test('CPU mean weights the final short interval and exposes unreadable interval coverage', () => {
  const summary = summarizeResourceSamples([sample('work', 100, null), sample('work', 100, 50, 1000),
    sample('work', 100, 200, 100), sample('work', 100, null, 250)]);
  const cpu = summary.phases.work.groups.total.cpuPercentOneCore;
  assert.equal(cpu.mean, 125); // Sample distribution is retained separately.
  assert.equal(cpu.cpuDeltaSeconds, .7);
  assert.equal(cpu.measuredIntervalMs, 1100);
  assert.equal(cpu.missingIntervalMs, 250);
  assert.ok(Math.abs(cpu.timeWeightedMean - 63.63636363636363) < .000001);
});

test('debug port owner must be a stable member of this IDE process tree', () => {
  const rows = [{pid: 10, ppid: 1, identity: '100'}, {pid: 11, ppid: 10, identity: '110'}, {pid: 20, ppid: 1, identity: '200'}];
  assert.deepEqual(verifyPortOwnership(10, '100', [11], rows, rows, 9231),
    {verified: true, rootPid: 10, rootIdentity: '100', port: 9231, ownerPids: [11]});
  assert.throws(() => verifyPortOwnership(10, '100', [20], rows, rows, 9231));
  assert.throws(() => verifyPortOwnership(10, '100', [], rows, rows, 9231));
  assert.throws(() => verifyPortOwnership(10, '100', [11], rows, rows.map(row => row.pid === 11 ? {...row, identity: '111'} : row), 9231));
  assert.throws(() => verifyPortOwnership(10, '100', [11], rows, rows.map(row => row.pid === 10 ? {...row, identity: '101'} : row), 9231));
});

test('older raw captures exclude process exit intervals without mutating the original measurements', () => {
  const root = {pid: 10, identity: '100', group: 'ide'};
  const child = {pid: 11, identity: '110', group: 'jcef'};
  const rows = [
    {...sample('work', 100, null), processes: [root, child]},
    {...sample('work', 100, 200), processes: [root, child]},
    {...sample('work', 100, 50), processes: [root]},
    {...sample('work', 100, 25), processes: [root]},
  ];
  const summary = summarizeResourceSamples(rows);
  assert.equal(summary.phases.work.groups.total.cpuPercentOneCore.timeWeightedMean, 112.5);
  assert.equal(summary.phases.work.groups.total.cpuPercentOneCore.measuredIntervalMs, 2000);
  assert.equal(summary.phases.work.groups.total.cpuPercentOneCore.missingIntervalMs, 1000);
  assert.equal(summary.phases.work.groups.jcef.cpuPercentOneCore.missingIntervalMs, 1000);
  assert.equal(summary.phases.work.groups.ide.cpuPercentOneCore.missingIntervalMs, 0);
  assert.equal(rows[2].groups.total.cpuPercentOneCore, 50);
});

test('empty summaries expose unavailable metrics instead of zero', () => {
  const summary = summarizeResourceSamples([]);
  assert.equal(summary.all.groups.total.workingSetSumBytes.mean, null);
  assert.deepEqual(summary.phases, {});
});
