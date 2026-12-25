namespace WattLedger.App;

/// <summary>
/// Точка входа единого процесса WattLedger (главная форма + дочерняя форма виджета
/// + системный трей — всё в одном процессе, никаких отдельных процессов).
/// Single-instance: глобальный mutex "WattLedger.App.Mutex". Повторный запуск
/// фокусирует существующее окно (FindWindow по заголовку "WattLedger" +
/// SendMessage c глобальным сообщением "WattLedger.ShowMain") и сам выходит.
/// </summary>
internal static class Program
{
    private const string MutexName = "WattLedger.App.Mutex";
    private const string MainWindowTitle = "WattLedger";
    private const string ShowMainMessage = "WattLedger.ShowMain";

    [STAThread]
    private static void Main()
    {
        using var mutex = new Mutex(true, MutexName, out bool createdNew);
        if (!createdNew)
        {
            // Второй запуск: фокус существующей главной формы, этот процесс выходит.
            IntPtr hwnd = NativeMethods.FindWindow(null, MainWindowTitle);
            if (hwnd != IntPtr.Zero)
            {
                int msg = NativeMethods.RegisterWindowMessage(ShowMainMessage);
                if (msg != 0)
                    NativeMethods.SendMessage(hwnd, (uint)msg, IntPtr.Zero, IntPtr.Zero);
            }
            return;
        }

        ServiceLauncher.EnsureService();

        ApplicationConfiguration.Initialize();
        Application.Run(new MainForm());
    }
}
