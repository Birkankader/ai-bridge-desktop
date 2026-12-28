-- When the account was closed; NULL while it is open.
ALTER TABLE customers ADD COLUMN deleted_at TEXT;
