/**
 * `JSON.stringify` that stops once the output passes [maxChars].
 *
 * Under the limit the result is exactly what `JSON.stringify` gives, so ordinary
 * log lines are unchanged. Over it the text is cut at [maxChars] and ends with a
 * marker, so it is no longer valid JSON. The point is that the work stops there
 * too: `JSON.stringify` builds the whole string first, and a logged transcript
 * (clicking a message logs every loaded message) froze the page while it did.
 *
 * Like `JSON.stringify` it throws on a cycle or a BigInt, and returns undefined
 * for a value it would drop (undefined, a function, a symbol).
 */
export function stringifyBounded(value: unknown, maxChars: number): string | undefined {
  const parts: string[] = [];
  let length = 0;
  const stack = new Set<object>();

  const push = (text: string): void => {
    if (length + text.length > maxChars) {
      parts.push(text.slice(0, maxChars - length));
      throw new BudgetExceeded();
    }
    parts.push(text);
    length += text.length;
  };

  /** Write [raw] as found under [key]; false when JSON would leave it out. */
  const write = (key: string, raw: unknown): boolean => {
    let v = raw;
    if ((typeof v === 'object' && v !== null) || typeof v === 'bigint') {
      const toJSON = (v as { toJSON?: unknown }).toJSON;
      if (typeof toJSON === 'function') v = toJSON.call(v, key);
    }
    if (v instanceof Number) v = Number(v);
    else if (v instanceof String) v = String(v);
    else if (v instanceof Boolean) v = v.valueOf();

    if (v === null) { push('null'); return true; }
    switch (typeof v) {
      case 'boolean': push(v ? 'true' : 'false'); return true;
      case 'number': push(Number.isFinite(v) ? String(v) : 'null'); return true;
      // Quote only what can still fit: a multi-megabyte string is the usual reason to stop.
      case 'string': push(JSON.stringify(v.length > maxChars ? v.slice(0, maxChars) : v)); return true;
      case 'bigint': throw new TypeError('Do not know how to serialize a BigInt');
      case 'object': break;
      default: return false;
    }

    const obj = v as object;
    if (stack.has(obj)) throw new TypeError('Converting circular structure to JSON');
    stack.add(obj);
    if (Array.isArray(obj)) {
      push('[');
      for (let i = 0; i < obj.length; i++) {
        if (i > 0) push(',');
        if (!write(String(i), obj[i])) push('null');
      }
      push(']');
    } else {
      push('{');
      let first = true;
      for (const k of Object.keys(obj)) {
        const mark = parts.length;
        const markLength = length;
        push(`${first ? '' : ','}${JSON.stringify(k)}:`);
        if (write(k, (obj as Record<string, unknown>)[k])) {
          first = false;
        } else {
          // Dropped property: take its key back out.
          parts.length = mark;
          length = markLength;
        }
      }
      push('}');
    }
    stack.delete(obj);
    return true;
  };

  try {
    if (!write('', value)) return undefined;
  } catch (err) {
    if (!(err instanceof BudgetExceeded)) throw err;
    return `${parts.join('')}…[truncated: over ${maxChars} characters]`;
  }
  return parts.join('');
}

class BudgetExceeded extends Error {}
