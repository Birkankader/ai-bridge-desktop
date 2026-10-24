/**
 * The part of a URL that may be written to the console: scheme, host and port.
 *
 * The console is forwarded to the backend log files (LogForwarder) and kept in
 * `window.ccgLogs`, and users attach those logs to bug reports. A URL opened for
 * the user can carry a live secret in its path or query — an MCP server's OAuth
 * `state` and `code_challenge`, a pairing code — so adapters log this instead.
 */
export function urlOriginForLog(url: string): string {
  try {
    const { origin } = new URL(url);
    // `javascript:`, `data:` and the like parse but have an opaque origin.
    return origin === 'null' ? '(invalid url)' : origin;
  } catch {
    return '(invalid url)';
  }
}
