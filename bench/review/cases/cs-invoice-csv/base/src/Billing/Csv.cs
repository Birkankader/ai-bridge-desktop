using System.Globalization;

namespace Example.Billing;

/// <summary>The CSV other programs read: comma separated, a dot in numbers, whatever the server's language.</summary>
public static class Csv
{
    /// <summary>A text field: in quotes when it holds a comma, a quote or a line break.</summary>
    public static string Text(string value) =>
        value.IndexOfAny([',', '"', '\r', '\n']) < 0 ? value : "\"" + value.Replace("\"", "\"\"") + "\"";

    public static string Date(DateOnly value) => value.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
}
