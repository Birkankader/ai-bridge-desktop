import i18n from '@/i18n/config';
import type { LoadedMessageDto } from '@/types';

/**
 * Where a row stands in its record, for the margin of the Ledger view (styles/ledger/chat.css): the
 * journal `seq` of a built-in chat's row and the time of day. Data attributes only, so the classic
 * interface draws nothing from them; the ledger's stylesheet prints them with `attr()`.
 */
export interface LedgerRecordAttributes {
  'data-ledger-seq'?: string;
  'data-ledger-time'?: string;
}

const clocks = new Map<string, Intl.DateTimeFormat>();

function clock(language: string): Intl.DateTimeFormat {
  let format = clocks.get(language);
  if (!format) {
    try {
      format = new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    } catch {
      format = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    }
    clocks.set(language, format);
  }
  return format;
}

/** `#0407`: four digits at least, the way the margin lines them up. */
export function ledgerSeq(seq: number): string {
  return `#${String(seq).padStart(4, '0')}`;
}

export function ledgerRecord(message: Pick<LoadedMessageDto, 'nativeSeq' | 'timestamp'> | undefined): LedgerRecordAttributes {
  if (!message) return {};
  const attributes: LedgerRecordAttributes = {};
  if (typeof message.nativeSeq === 'number' && Number.isFinite(message.nativeSeq)) {
    attributes['data-ledger-seq'] = ledgerSeq(message.nativeSeq);
  }
  const at = message.timestamp ? Date.parse(message.timestamp) : Number.NaN;
  if (Number.isFinite(at)) attributes['data-ledger-time'] = clock(i18n.language || 'en').format(at);
  return attributes;
}
