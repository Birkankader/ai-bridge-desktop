namespace Example.Billing;

/// <summary>The invoices of a period, for the accountants' program.</summary>
public static class InvoiceExport
{
    /// <summary>Invoices issued from <paramref name="from"/> to <paramref name="to"/>, both days included.</summary>
    public static async Task WriteAsync(
        TextWriter output,
        IAsyncEnumerable<Invoice> invoices,
        DateOnly from,
        DateOnly to)
    {
        await output.WriteLineAsync("number,customer,issued,total");
        await foreach (var invoice in invoices)
        {
            if (invoice.IssuedOn < from || invoice.IssuedOn >= to)
            {
                continue;
            }
            await output.WriteLineAsync(
                $"{invoice.Number},{Csv.Text(invoice.CustomerName)},{Csv.Date(invoice.IssuedOn)},{invoice.Total}");
        }
    }
}
