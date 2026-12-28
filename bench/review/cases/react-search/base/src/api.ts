export interface Customer {
  id: number;
  name: string;
  city: string;
}

export async function getJson<T>(path: string): Promise<T> {
  const response = await fetch(path, { headers: { accept: "application/json" } });
  if (!response.ok) {
    throw new Error(`${path} answered ${response.status}`);
  }
  return (await response.json()) as T;
}

/** The ten customers opened last. */
export function recentCustomers(): Promise<Customer[]> {
  return getJson<Customer[]>("/api/customers/recent");
}
