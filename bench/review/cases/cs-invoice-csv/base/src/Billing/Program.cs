using System.Globalization;

var builder = WebApplication.CreateBuilder(args);
var culture = new CultureInfo(builder.Configuration["Hosting:Culture"] ?? "en-US");
CultureInfo.DefaultThreadCurrentCulture = culture;
CultureInfo.DefaultThreadCurrentUICulture = culture;

var app = builder.Build();
app.MapGet("/health", () => "ok");
app.Run();
