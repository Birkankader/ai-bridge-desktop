import { describe, it, expect } from 'vitest';
import { ledgerRecord, ledgerSeq } from '../ledgerRecord';

describe('ledgerRecord', () => {
  it('numbers a built-in row with four digits at least', () => {
    expect(ledgerSeq(7)).toBe('#0007');
    expect(ledgerSeq(407)).toBe('#0407');
    expect(ledgerSeq(123456)).toBe('#123456');
  });

  it('gives a built-in row its number and time, and another agent its time alone', () => {
    const native = ledgerRecord({ nativeSeq: 407, timestamp: '2026-12-08T09:05:00Z' });
    expect(native['data-ledger-seq']).toBe('#0407');
    expect(native['data-ledger-time']).toMatch(/\d{2}.\d{2}/);

    const claude = ledgerRecord({ timestamp: '2026-12-08T09:05:00Z' });
    expect(claude).not.toHaveProperty('data-ledger-seq');
    expect(claude['data-ledger-time']).toMatch(/\d{2}.\d{2}/);
  });

  it('draws nothing it cannot read', () => {
    expect(ledgerRecord(undefined)).toEqual({});
    expect(ledgerRecord({ timestamp: 'not a time' })).toEqual({});
    expect(ledgerRecord({ nativeSeq: Number.NaN })).toEqual({});
  });
});
