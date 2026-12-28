using System.Globalization;

namespace Example.Billing;

public static class CustomerExport
{
    public static async Task WriteAsync(TextWriter output, IAsyncEnumerable<(string Name, decimal Balance)> customers)
    {
        await output.WriteLineAsync("name,balance");
        await foreach (var (name, balance) in customers)
        {
            await output.WriteLineAsync($"{Csv.Text(name)},{balance.ToString(CultureInfo.InvariantCulture)}");
        }
    }
}
