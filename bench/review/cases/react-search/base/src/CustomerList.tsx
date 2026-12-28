import type { Customer } from "./api";

export function CustomerList({ customers }: { customers: Customer[] }) {
  if (customers.length === 0) {
    return <p>No customers.</p>;
  }
  return (
    <ul>
      {customers.map((customer) => (
        <li key={customer.id}>
          <a href={`/customers/${customer.id}`}>{customer.name}</a> <span>{customer.city}</span>
        </li>
      ))}
    </ul>
  );
}
