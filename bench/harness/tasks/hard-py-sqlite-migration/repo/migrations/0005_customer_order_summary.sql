-- One row per customer with the number and total of their orders that were not cancelled.
-- Used by the top customers report.
CREATE VIEW customer_order_summary AS
SELECT
    c.id AS customer_id,
    c.full_name AS full_name,
    c.city AS city,
    COUNT(o.id) AS order_count,
    COALESCE(SUM(o.total_cents), 0) AS total_cents
FROM customers c
LEFT JOIN orders o ON o.customer_id = c.id AND o.status != 'cancelled'
GROUP BY c.id;
