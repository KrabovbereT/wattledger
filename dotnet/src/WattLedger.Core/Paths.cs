namespace WattLedger.Core;

/// <summary>
/// Пути приложения (порт paths.rs).
/// data_dir — %ProgramData%\WattLedger, переопределяется окружением WATTLEDGER_DATA_DIR.
/// </summary>
public static class Paths
{
    /// Каталог данных: env WATTLEDGER_DATA_DIR, иначе %ProgramData%\WattLedger.
    public static string DataDir()
    {
        var env = Environment.GetEnvironmentVariable("WATTLEDGER_DATA_DIR");
        if (!string.IsNullOrEmpty(env))
        {
            return env;
        }
        return Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            "WattLedger");
    }

    /// data_dir/wattledger.db
    public static string DbPath() => Path.Combine(DataDir(), "wattledger.db");

    /// data_dir/logs
    public static string LogsDir() => Path.Combine(DataDir(), "logs");

    /// %ProgramFiles%\WattLedger
    public static string InstallDir() => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
        "WattLedger");

    /// data_dir/tmp
    public static string TmpDir() => Path.Combine(DataDir(), "tmp");

    /// Создать data_dir, logs и tmp.
    public static void EnsureDirs()
    {
        Directory.CreateDirectory(DataDir());
        Directory.CreateDirectory(LogsDir());
        Directory.CreateDirectory(TmpDir());
    }

    /// logs/wattledger-{date_tag}.log
    public static string LogFileForDay(string dateTag)
        => Path.Combine(LogsDir(), $"wattledger-{dateTag}.log");

    /// path находится под parent (канонализация + префикс).
    public static bool IsUnder(string path, string parent)
    {
        string full = Path.GetFullPath(path);
        string fullParent = Path.GetFullPath(parent);
        return full.StartsWith(fullParent, StringComparison.OrdinalIgnoreCase);
    }
}
