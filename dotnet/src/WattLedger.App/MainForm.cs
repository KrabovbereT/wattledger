using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace WattLedger.App;

/// <summary>
/// Главная форма: WinForms-форма с WebView2 Dock.Fill, загружает ui/index.html.
/// Окно создаётся СКРЫТЫМ; показывается только после EnsureCoreWebView2Async и
/// NavigationCompleted с IsSuccess==true. Заголовок — "WattLedger" (не путь exe).
/// Крестик = Hide() в трей (системный трей: NotifyIcon), выход — только явный
/// ("Выход" в трея или WebMessage "exit").
/// WebSocket-клиент подключается к службе (127.0.0.1:8765) и передаёт снимки в WebView2.
/// </summary>
public sealed class MainForm : Form
{
    private readonly WebView2 webView;
    private readonly NotifyIcon trayIcon;
    private readonly ContextMenuStrip trayMenu;
    private WidgetForm? widget;
    private bool exiting;
    private readonly uint showMainMsg;
    private readonly WsClient wsClient;

    public MainForm()
    {
        Text = "WattLedger";
        ShowInTaskbar = true;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(1180, 760);
        MinimumSize = new Size(640, 420);
        Icon = AppIcon.Load();

        // Глобальное сообщение для фокуса от второго запуска (single-instance).
        showMainMsg = (uint)NativeMethods.RegisterWindowMessage("WattLedger.ShowMain");

        webView = new WebView2 { Dock = DockStyle.Fill };
        Controls.Add(webView);

        trayMenu = new ContextMenuStrip();
        trayMenu.Items.Add("Открыть WattLedger", null, (_, _) => ShowMainWindow());
        trayMenu.Items.Add("Виджет", null, (_, _) => ToggleWidget());
        trayMenu.Items.Add(new ToolStripSeparator());
        trayMenu.Items.Add("Выход", null, (_, _) => ExitApp());

        trayIcon = new NotifyIcon
        {
            Icon = AppIcon.Load(),
            Text = "WattLedger",
            Visible = true,
            ContextMenuStrip = trayMenu
        };
        trayIcon.DoubleClick += (_, _) => ShowMainWindow();

        // WebSocket-клиент
        wsClient = new WsClient();
        wsClient.OnMessage += OnWsMessage;
        wsClient.OnClosed += OnWsClosed;

        Visible = false;
        BeginInitAsync();
    }

    private async void BeginInitAsync()
    {
        try
        {
            var env = await UiPaths.CreateEnvironment();
            var ctrlOpts = env.CreateCoreWebView2ControllerOptions();
            ctrlOpts.DefaultBackgroundColor = Color.White;
            await webView.EnsureCoreWebView2Async(env, ctrlOpts);
            webView.CoreWebView2.WebMessageReceived += OnWebMessage;

            string? ui = UiPaths.FindUiFile("index.html");
            if (ui is null)
            {
                ShowInfo("WattLedger: не найден ui/index.html");
                return;
            }
            webView.CoreWebView2.NavigationCompleted += OnNavigationCompleted;
            webView.CoreWebView2.Navigate(new Uri(ui).AbsoluteUri);

            // Подключение к службе
            try
            {
                await wsClient.ConnectAsync("127.0.0.1", 8765);
            }
            catch
            {
                // Служба не доступна — UI продолжит работу, но без данных
            }
        }
        catch (Exception ex)
        {
            ShowInfo($"WattLedger: WebView2 не инициализирован: {ex.Message}");
        }
    }

    private void OnNavigationCompleted(object? sender, CoreWebView2NavigationCompletedEventArgs e)
    {
        if (e.IsSuccess) ShowMainWindow();
    }

    private void OnWebMessage(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        HandleWebMessage(e.TryGetWebMessageAsString());
    }

    public void HandleWebMessage(string msg)
    {
        if (msg.Contains("show_widget")) ShowWidget();
        else if (msg == "exit") ExitApp();
        else if (msg.Contains("show-main")) ShowMainWindow();
        else if (msg.Contains("hide-widget") || msg.Contains("close_widget")) widget?.HideWidget();
        else
        {
            // Отправить команду в службу
            wsClient.Send(msg);
        }
    }

    /// <summary>Полученное сообщение от службы → WebView2.</summary>
    void OnWsMessage(string json)
    {
        if (!IsDisposed && webView.CoreWebView2 != null)
        {
            webView.CoreWebView2.PostWebMessageAsJson(json);
        }
    }

    void OnWsClosed()
    {
        // Соединение разорвано — можно попробовать переподключиться
        // Пока просто логируем (в трей будет индикатор)
    }

    public void ShowWidget()
    {
        if (widget is null) widget = new WidgetForm(this);
        widget.ShowWidget();
    }

    private void ToggleWidget()
    {
        if (widget is null) { ShowWidget(); return; }
        if (widget.Visible) widget.HideWidget();
        else widget.ShowWidget();
    }

    public void ShowMainWindow()
    {
        if (!Visible) Show();
        if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
        NativeMethods.SetForegroundWindow(Handle);
    }

    public void ExitApp()
    {
        if (exiting) return;
        exiting = true;
        wsClient.Dispose();
        trayIcon.Visible = false;
        widget?.ForceClose();
        Close();
    }

    private void ShowInfo(string text)
    {
        var label = new Label
        {
            Dock = DockStyle.Fill,
            Text = text,
            TextAlign = ContentAlignment.MiddleCenter,
            Font = new Font("Segoe UI", 13f),
            BackColor = Color.FromArgb(15, 23, 42),
            ForeColor = Color.FromArgb(226, 232, 240)
        };
        Controls.Add(label);
        label.BringToFront();
        Show();
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (!exiting && e.CloseReason == CloseReason.UserClosing)
        {
            e.Cancel = true;
            Hide();
            return;
        }
        base.OnFormClosing(e);
    }

    protected override void WndProc(ref Message m)
    {
        if (showMainMsg != 0 && m.Msg == showMainMsg)
        {
            ShowMainWindow();
            return;
        }
        base.WndProc(ref m);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            wsClient.Dispose();
            trayIcon.Dispose();
            trayMenu.Dispose();
            widget?.Dispose();
        }
        base.Dispose(disposing);
    }
}
