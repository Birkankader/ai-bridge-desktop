import { useEffect, useState } from "react";
import { type Customer, recentCustomers, searchCustomers } from "./api";
import { CustomerList } from "./CustomerList";

const TYPING_PAUSE_MS = 250;

export function CustomersPage() {
  const [words, setWords] = useState("");
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [error, setError] = useState<string | null>(null);

  // The recent customers while the box is empty, else the ones the words find, asked once the
  // typing pauses.
  useEffect(() => {
    const wanted = words.trim();
    const timer = setTimeout(
      () => {
        const asked = wanted === "" ? recentCustomers() : searchCustomers(wanted);
        asked
          .then((found) => {
            setCustomers(found);
            setError(null);
          })
          .catch((reason: Error) => setError(reason.message));
      },
      wanted === "" ? 0 : TYPING_PAUSE_MS,
    );
    return () => clearTimeout(timer);
  }, [words]);

  return (
    <main>
      <h1>Customers</h1>
      <input
        type="search"
        aria-label="Find a customer"
        value={words}
        onChange={(event) => setWords(event.target.value)}
      />
      {error ? <p role="alert">{error}</p> : <CustomerList customers={customers} />}
    </main>
  );
}
