/** What a route is given: who calls, from the session, and what the address and query say. */
export interface Call {
  tenantId: string;
  roles: readonly string[];
  params: Record<string, string>;
  query: Record<string, string | undefined>;
}

export interface Answer {
  status: number;
  body?: unknown;
}

export type Route = (call: Call) => Promise<Answer>;

export const FORBIDDEN: Answer = { status: 403, body: { error: "forbidden" } };
export const NOT_FOUND: Answer = { status: 404, body: { error: "not found" } };

export function conflict(message: string): Answer {
  return { status: 409, body: { error: message } };
}
