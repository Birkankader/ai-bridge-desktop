/** What a route is given: the customer is the one the session cookie names. */
export interface Call {
  customerId: string;
  params: Record<string, string>;
}

export interface Answer {
  status: number;
  body?: unknown;
  headers?: Record<string, string>;
}

export type Route = (call: Call) => Promise<Answer>;

export const NOT_FOUND: Answer = { status: 404, body: { error: "not found" } };
