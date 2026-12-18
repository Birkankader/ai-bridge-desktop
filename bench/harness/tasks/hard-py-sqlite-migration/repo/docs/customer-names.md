# Customer names: given name and family name

Status: agreed; to be done as migration 0007.

A customer has one `full_name` today, stored as it was entered. We want to sort and greet
customers by family name later, so the name is split into a given name and a family name.

## The schema after 0007

- `customers.given_name TEXT NOT NULL DEFAULT ''` and `customers.family_name TEXT NOT NULL DEFAULT ''`.
- `customers.full_name` is removed.
- An index `idx_customers_family_given` on `customers (family_name, given_name)`, in that order.
- Every customer keeps its id, so every order still belongs to the same customer.

## Splitting a name

The backfill of the existing rows and the names entered through the app afterwards
(`create`, `rename`) follow the same rules:

1. Every run of whitespace (spaces, tabs, line breaks) becomes a single space, and whitespace
   at either end is removed.
2. A name that contains a comma is in the form "Family, Given": the family name is the text
   before the first comma and the given name is the text after it, each without spaces at
   either end. Either can be empty.
3. Otherwise, a name of one word is a given name: the family name is empty.
4. A name of two or more words: the last word is the family name and the words before it
   are the given name. Particles are not recognised: "Ludwig van Beethoven" is given name
   "Ludwig van", family name "Beethoven". Someone who wants "van Beethoven" as family name
   enters "van Beethoven, Ludwig".
5. An empty name, or one of whitespace only, gives two empty strings.

| full_name | given_name | family_name |
|---|---|---|
| `Anna Schmidt` | `Anna` | `Schmidt` |
| `  Jean   Paul Sartre ` | `Jean Paul` | `Sartre` |
| `Madonna` | `Madonna` | (empty) |
| `van der Berg, Anna Maria` | `Anna Maria` | `van der Berg` |
| (empty) | (empty) | (empty) |

## What stays the same

The display name becomes the given name and the family name joined by one space, an empty
part left out. For every name that can be stored, that is exactly the display name of today,
so the documented behaviour in the README (display names, search, the reports, the CSV
export) does not change.

`Customer` gains `given_name` and `family_name` and loses `full_name`; `display_name` stays.
`create(name, ...)` and `rename(customer_id, name)` keep taking one name and split it.
