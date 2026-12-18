-- The customers by city report reads customers city by city, in name order.
CREATE INDEX idx_customers_city_name ON customers (city, full_name);
