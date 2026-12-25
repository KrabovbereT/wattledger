using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

namespace WattLedger.Service;

/// <summary>
/// WebSocket-сервер (localhost-only) с корректным асинхронным чтением кадров RFC 6455.
/// Поддерживает: рассылку снимков, обработку JSON-команд, pong/close.
/// </summary>
public sealed class WsServer : IDisposable
{
    const string Magic = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    const int ReadTimeoutMs = 2000;

    readonly int port;
    TcpListener? listener;
    readonly CancellationTokenSource cts = new();
    string latest = "";

    /// <summary>Обработчик команды клиента: JSON-строка → JSON-ответ (null = молчать).</summary>
    public Func<string, string?>? OnCommand { get; set; }

    /// <summary>Интервал рассылки снимка, мс.</summary>
    public int PublishMs { get; set; } = 1000;

    public WsServer(int port) => this.port = port;

    public void Publish(string json) => latest = json;

    public void Start()
    {
        listener = new TcpListener(IPAddress.Loopback, port);
        listener.Start();
        _ = Task.Run(AcceptLoop);
    }

    async Task AcceptLoop()
    {
        var token = cts.Token;
        while (!token.IsCancellationRequested)
        {
            TcpClient socket;
            try
            {
                socket = await listener!.AcceptTcpClientAsync(token);
            }
            catch (ObjectDisposedException) { break; }
            catch (Exception) { break; }

            socket.NoDelay = true;
            _ = Task.Run(() => HandleClient(socket));
        }
    }

    async Task HandleClient(TcpClient socket)
    {
        var stream = socket.GetStream();
        try
        {
            // --- HTTP handshake ---
            var head = new List<byte>();
            var one = new byte[1];
            while (true)
            {
                int n = await ReadWithTimeoutAsync(stream, one, 0, 1, ReadTimeoutMs);
                if (n <= 0) return;
                head.Add(one[0]);
                if (head.Count >= 4 && head[head.Count - 4] == '\r' && head[head.Count - 3] == '\n'
                    && head[head.Count - 2] == '\r' && head[head.Count - 1] == '\n')
                    break;
                if (head.Count > 8192) return;
            }
            string req = Encoding.ASCII.GetString(head.ToArray());
            string? key = null;
            foreach (var line in req.Split("\r\n"))
            {
                int colon = line.IndexOf(':');
                if (colon < 0) continue;
                string name = line.Substring(0, colon).Trim();
                string val = line.Substring(colon + 1).Trim();
                if (name.Equals("Sec-WebSocket-Key", StringComparison.OrdinalIgnoreCase)) key = val;
            }
            if (key == null) return;

            using var sha1 = SHA1.Create();
            string accept = Convert.ToBase64String(sha1.ComputeHash(Encoding.ASCII.GetBytes(key + Magic)));
            string resp = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: "
                + accept + "\r\n\r\n";
            var respBytes = Encoding.ASCII.GetBytes(resp);
            await stream.WriteAsync(respBytes, 0, respBytes.Length, cts.Token);

            // --- WebSocket duplex loop ---
            int lastSentLen = -1;
            var sendBuf = new List<byte>();
            var frameHeader = new byte[8];
            var payload = new byte[64 * 1024];

            while (!cts.Token.IsCancellationRequested)
            {
                // 1) Публикация снимка
                string cur = latest;
                if (cur.Length != lastSentLen && cur.Length > 0)
                {
                    var text = Encoding.UTF8.GetBytes(cur);
                    BuildTextFrame(sendBuf, text);
                    await stream.WriteAsync(sendBuf.ToArray(), 0, sendBuf.Count, cts.Token);
                    lastSentLen = cur.Length;
                }

                // 2) Асинхронное чтение кадра с таймаутом
                int headerBytes = await ReadWithTimeoutAsync(stream, frameHeader, 0, 2, ReadTimeoutMs);
                if (headerBytes < 2) break; // timeout or closed

                int opcode = frameHeader[0] & 0x0F;
                bool masked = (frameHeader[1] & 0x80) != 0;
                long len = frameHeader[1] & 0x7F;

                if (len == 126)
                {
                    if (await ReadWithTimeoutAsync(stream, frameHeader, 0, 2, ReadTimeoutMs) < 2) break;
                    len = (frameHeader[0] << 8) | frameHeader[1];
                }
                else if (len == 127)
                {
                    var big = new byte[8];
                    if (await ReadWithTimeoutAsync(stream, big, 0, 8, ReadTimeoutMs) < 8) break;
                    len = 0;
                    for (int i = 0; i < 8; i++) len = (len << 8) | big[i];
                }

                byte[] maskKey = Array.Empty<byte>();
                if (masked)
                {
                    maskKey = new byte[4];
                    if (await ReadWithTimeoutAsync(stream, maskKey, 0, 4, ReadTimeoutMs) < 4) break;
                }

                if (len > 0)
                {
                    if (len > payload.Length) { await stream.WriteAsync(BuildClose(), 0, 4, cts.Token); break; }
                    int totalRead = 0;
                    while (totalRead < len)
                    {
                        int n = await ReadWithTimeoutAsync(stream, payload, totalRead, (int)(len - totalRead), ReadTimeoutMs);
                        if (n <= 0) break;
                        totalRead += n;
                    }
                    if (totalRead < len) break;

                    if (masked)
                        for (int i = 0; i < len; i++) payload[i] ^= maskKey[i % 4];
                }

                // 3) Обработка opcode
                if (opcode == 8) break; // close
                if (opcode == 9) // pong
                {
                    var pong = new byte[2 + (int)len];
                    pong[0] = 0x89;
                    pong[1] = (byte)len;
                    Array.Copy(payload, 0, pong, 2, len);
                    await stream.WriteAsync(pong, 0, pong.Length, cts.Token);
                    continue;
                }
                if (opcode == 1) // text
                {
                    string txt = Encoding.UTF8.GetString(payload, 0, (int)len);
                    string? answer = OnCommand?.Invoke(txt);
                    if (answer != null)
                    {
                        var ab = Encoding.UTF8.GetBytes(answer);
                        sendBuf.Clear();
                        BuildTextFrame(sendBuf, ab);
                        await stream.WriteAsync(sendBuf.ToArray(), 0, sendBuf.Count, cts.Token);
                    }
                }
            }
        }
        catch (Exception)
        {
            // соединение рвётся — тихо выходим
        }
        finally
        {
            socket.Close();
        }
    }

    /// <summary>Асинхронное чтение с таймаутом. Возвращает число прочитанных байт, 0 при таймауте.</summary>
    static async Task<int> ReadWithTimeoutAsync(NetworkStream stream, byte[] buffer, int offset, int count, int timeoutMs)
    {
        using var cts = new CancellationTokenSource(timeoutMs);
        var token = cts.Token;
        var readTask = stream.ReadAsync(buffer, offset, count, token);
        var delayTask = Task.Delay(timeoutMs, token);
        var completed = await Task.WhenAny(readTask, delayTask);
        if (completed == readTask)
        {
            try { return readTask.Result; }
            catch { return 0; }
        }
        return 0; // timeout
    }

    static void BuildTextFrame(List<byte> outBuf, byte[] text)
    {
        outBuf.Clear();
        outBuf.Add(0x81); // FIN + text opcode
        if (text.Length < 126) outBuf.Add((byte)text.Length);
        else if (text.Length <= 65535)
        {
            outBuf.Add(126);
            outBuf.Add((byte)(text.Length >> 8));
            outBuf.Add((byte)(text.Length & 0xFF));
        }
        else
        {
            outBuf.Add(127);
            for (int i = 7; i >= 0; i--) outBuf.Add((byte)((long)text.Length >> (8 * i)));
        }
        outBuf.AddRange(text);
    }

    static byte[] BuildClose() => new byte[] { 0x88, 0x80, 0x00, 0x00 };
    static byte[] BuildPong(byte[] payload, int len)
    {
        var b = new byte[2 + len];
        b[0] = 0x89;
        b[1] = (byte)len;
        Array.Copy(payload, 0, b, 2, len);
        return b;
    }

    public void Dispose()
    {
        cts.Cancel();
        listener?.Stop();
    }
}
