using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

namespace WattLedger.App;

/// <summary>
/// Простой WebSocket-клиент (localhost-only) без внешних библиотек.
/// Поддерживает текстовые кадры, pong, close.
/// </summary>
sealed class WsClient : IDisposable
{
    const string Magic = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

    readonly TcpClient client = new();
    readonly CancellationTokenSource cts = new();
    bool connected;

    /// <summary>Полученное текстовое сообщение.</summary>
    public event Action<string>? OnMessage;

    /// <summary>Соединение разорвано.</summary>
    public event Action? OnClosed;

    public bool IsConnected => connected;

    public async Task ConnectAsync(string host, int port)
    {
        await client.ConnectAsync(host, port);
        client.NoDelay = true;
        connected = true;

        // WebSocket handshake
        var key = GenerateKey();
        var req = $"GET / HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n";
        var reqBytes = Encoding.ASCII.GetBytes(req);
        await client.GetStream().WriteAsync(reqBytes, 0, reqBytes.Length);

        // Read response
        var buf = new byte[4096];
        var n = await client.GetStream().ReadAsync(buf, 0, buf.Length, cts.Token);
        string resp = Encoding.ASCII.GetString(buf, 0, n);
        if (!resp.Contains("101"))
        {
            connected = false;
            throw new Exception("WebSocket handshake failed");
        }

        // Start receive loop
        _ = Task.Run(ReceiveLoop);
    }

    static string GenerateKey()
    {
        var bytes = new byte[16];
        using var rng = RandomNumberGenerator.Create();
        rng.GetBytes(bytes);
        return Convert.ToBase64String(bytes);
    }

    async Task ReceiveLoop()
    {
        var stream = client.GetStream();
        var payload = new byte[64 * 1024];
        var frame = new byte[8];

        while (!cts.Token.IsCancellationRequested && connected)
        {
            try
            {
                // Read frame header
                int needed = 2;
                while (needed > 0)
                {
                    int n = await stream.ReadAsync(frame, 2 - needed, needed, cts.Token);
                    if (n <= 0) { connected = false; break; }
                    needed -= n;
                }
                if (!connected) break;

                bool masked = (frame[1] & 0x80) != 0;
                long len = frame[1] & 0x7F;
                int headerOff = 2;
                if (len == 126)
                {
                    needed = 2;
                    while (needed > 0)
                    {
                        int n = await stream.ReadAsync(frame, headerOff, needed, cts.Token);
                        if (n <= 0) { connected = false; break; }
                        needed -= n;
                        headerOff += n;
                    }
                    if (!connected) break;
                    len = (frame[headerOff - 2] << 8) | frame[headerOff - 1];
                }
                else if (len == 127)
                {
                    var big = new byte[8];
                    needed = 8;
                    while (needed > 0)
                    {
                        int n = await stream.ReadAsync(big, 8 - needed, needed, cts.Token);
                        if (n <= 0) { connected = false; break; }
                        needed -= n;
                    }
                    if (!connected) break;
                    len = 0;
                    for (int i = 0; i < 8; i++) len = (len << 8) | big[i];
                }

                byte[] maskKey = Array.Empty<byte>();
                if (masked)
                {
                    maskKey = new byte[4];
                    needed = 4;
                    while (needed > 0)
                    {
                        int n = await stream.ReadAsync(maskKey, 4 - needed, needed, cts.Token);
                        if (n <= 0) { connected = false; break; }
                        needed -= n;
                    }
                    if (!connected) break;
                }

                if (len <= 0) continue;
                if (len > payload.Length) { connected = false; break; }

                needed = (int)len;
                while (needed > 0)
                {
                    int n = await stream.ReadAsync(payload, (int)len - needed, needed, cts.Token);
                    if (n <= 0) { connected = false; break; }
                    needed -= n;
                }
                if (!connected) break;

                if (masked)
                    for (int i = 0; i < len; i++) payload[i] ^= maskKey[i % 4];

                // Opcode 1 = text
                if ((frame[0] & 0x0F) == 1)
                {
                    string txt = Encoding.UTF8.GetString(payload, 0, (int)len);
                    OnMessage?.Invoke(txt);
                }
                // Opcode 8 = close
                else if ((frame[0] & 0x0F) == 8)
                {
                    connected = false;
                    OnClosed?.Invoke();
                    break;
                }
                // Opcode 9 = pong
                else if ((frame[0] & 0x0F) == 9)
                {
                    // Send pong back
                    var pong = new byte[2 + (int)len];
                    pong[0] = 0x89;
                    pong[1] = (byte)len;
                    Array.Copy(payload, 0, pong, 2, len);
                    await stream.WriteAsync(pong, 0, pong.Length, cts.Token);
                }
            }
            catch (Exception)
            {
                connected = false;
                OnClosed?.Invoke();
                break;
            }
        }
    }

    public void Send(string text)
    {
        if (!connected) return;
        var textBytes = Encoding.UTF8.GetBytes(text);
        var frame = new List<byte>();
        frame.Add(0x82); // FIN + text
        if (textBytes.Length < 126)
            frame.Add((byte)textBytes.Length);
        else if (textBytes.Length <= 65535)
        {
            frame.Add(126);
            frame.Add((byte)(textBytes.Length >> 8));
            frame.Add((byte)(textBytes.Length & 0xFF));
        }
        else
        {
            frame.Add(127);
            for (int i = 7; i >= 0; i--) frame.Add((byte)((long)textBytes.Length >> (8 * i)));
        }
        frame.AddRange(textBytes);

        try
        {
            client.GetStream().Write(frame.ToArray(), 0, frame.Count);
        }
        catch { connected = false; }
    }

    public void Dispose()
    {
        cts.Cancel();
        connected = false;
        client.Close();
    }
}
