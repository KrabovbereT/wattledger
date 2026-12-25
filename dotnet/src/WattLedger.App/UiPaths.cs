using Microsoft.Web.WebView2.Core;

namespace WattLedger.App;

/// <summary>
/// Пути к UI (reusing ui/index.html, ui/widget.html без изменений) и к папке
/// пользовательских данных WebView2. От каталога сборки поднимаемся вверх по дереву
/// репозитория (bin\Release\net11.0-windows -> ... -> wattledger).
/// </summary>
internal static class UiPaths
{
    public static string? FindUiFile(string fileName)
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        for (int i = 0; i < 10 && dir is not null; i++)
        {
            string candidate = Path.Combine(dir.FullName, "ui", fileName);
            if (File.Exists(candidate)) return candidate;
            dir = dir.Parent;
        }
        string near = Path.Combine(AppContext.BaseDirectory, "ui", fileName);
        return File.Exists(near) ? near : null;
    }

    public static string UserDataFolder()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        for (int i = 0; i < 10 && dir is not null; i++)
        {
            string dotnetDir = Path.Combine(dir.FullName, "dotnet");
            if (Directory.Exists(dotnetDir))
            {
                string p = Path.Combine(dotnetDir, "app-userdata");
                Directory.CreateDirectory(p);
                return p;
            }
            dir = dir.Parent;
        }
        string fallback = Path.Combine(AppContext.BaseDirectory, "app-userdata");
        Directory.CreateDirectory(fallback);
        return fallback;
    }

    public static Task<CoreWebView2Environment> CreateEnvironment()
    {
        return CoreWebView2Environment.CreateAsync(null, UserDataFolder(), null);
    }
}
