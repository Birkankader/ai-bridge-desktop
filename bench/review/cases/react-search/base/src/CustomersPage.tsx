import { useEffect, useState } from "react";
import { type Customer, recentCustomers } from "./api";
import { CustomerList } from "./CustomerList";

export function CustomersPage() {
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let gone = false;
    recentCustomers()
      .then((found) => !gone && setCustomers(found))
      .catch((reason: Error) => !gone && setError(reason.message));
    return () => {
      gone = true;
    };
  }, []);

  return (
    <main>
      <h1>Customers</h1>
      {error ? <p role="alert">{error}</p> : <CustomerList customers={customers} />}
    </main>
  );
}
