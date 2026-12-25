using System.Diagnostics;
using System.Net.Sockets;

namespace WattLedger.App;

/// <summary>
/// При старте проверяем 127.0.0.1:8765; если сервис не поднят — запускаем
/// WattLedger.Service.exe рядом с нашим exe (без окна) и ждём до 10 секунд.
/// Если сервис не поднялся — приложение всё равно продолжает старт (UI сам
/// сообщит об отсутствии WS; пустых чёрных окон не создаём).
/// </summary>
internal static class ServiceLauncher
{
    private const int Port = 8765;

    public static void EnsureService()
    {
        if (PortOpen()) return;

        string svc = Path.Combine(AppContext.BaseDirectory, "WattLedger.Service.exe");
        if (!File.Exists(svc)) return;

        var psi = new ProcessStartInfo(svc)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Path.GetDirectoryName(svc)!
        };
        try { Process.Start(psi); } catch { return; }

        DateTime deadline = DateTime.UtcNow.AddSeconds(10);
        while (DateTime.UtcNow < deadline)
        {
            Thread.Sleep(250);
            if (PortOpen()) return;
        }
    }

    private static bool PortOpen()
    {
        try
        {
            using var client = new TcpClient();
            var task = client.ConnectAsync("127.0.0.1", Port);
            return task.Wait(300) && !task.IsFaulted && client.Connected;
        }
        catch
        {
            return false;
        }
    }
}
