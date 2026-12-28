namespace Example.Billing;

public sealed record Invoice(string Number, string CustomerName, DateOnly IssuedOn, decimal Total);
