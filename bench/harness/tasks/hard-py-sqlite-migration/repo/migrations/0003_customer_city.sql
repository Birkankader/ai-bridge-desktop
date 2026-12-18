-- The city a customer lives in, for the delivery rounds. Unknown for older customers.
ALTER TABLE customers ADD COLUMN city TEXT;
