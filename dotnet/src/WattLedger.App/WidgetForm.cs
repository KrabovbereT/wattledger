using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace WattLedger.App;

/// <summary>
/// Виджет: ДОЧЕРНЯЯ форма того же процесса (никаких отдельных процессов).
/// FormBorderStyle.None, TopMost=true, ShowInTaskbar=false (нет дублей в Alt+Tab),
/// прозрачный фон: CoreWebView2Controller.DefaultBackgroundColor = Transparent +
/// TransparencyKey. Грузит ui/widget.html. Перетаскивание мышью: WM_NCHITTEST
/// (верхняя зона) и MouseDown на полосе заголовка (WM_NCLBUTTONDOWN, HTCAPTION).
/// Закрытие виджета (кнопка в HTML -> close_widget, Esc) = Hide(), НЕ выход приложения.
/// </summary>
public sealed class WidgetForm : Form
{
    private const int DragBarHeight = 34;

    private readonly WebView2 webView;
    private readonly Panel dragBar;
    private readonly MainForm owner;
    private bool initialized;
    private bool initStarted;
    private bool pendingShow;

    public WidgetForm(MainForm owner)
    {
        this.owner = owner;
        Owner = owner;
        Text = "WattLedgerWidget";
        FormBorderStyle = FormBorderStyle.None;
        TopMost = true;
        ShowInTaskbar = false;
        StartPosition = FormStartPosition.Manual;
        ClientSize = new Size(330, 240);

        Rectangle wa = Screen.PrimaryScreen?.WorkingArea
            ?? new Rectangle(0, 0, 1280, 1024);
        Location = new Point(wa.Right - 344, wa.Top + 16);

        BackColor = Color.Black;
        TransparencyKey = Color.Black;
        KeyPreview = true;

        dragBar = new Panel
        {
            Dock = DockStyle.Top,
            Height = DragBarHeight,
            BackColor = Color.FromArgb(30, 41, 59)
        };
        dragBar.MouseDown += OnDragBarMouseDown;

        webView = new WebView2 { Dock = DockStyle.Fill };
        Controls.Add(webView);
        Controls.Add(dragBar);

        KeyDown += (_, e) =>
        {
            if (e.KeyCode == Keys.Escape) HideWidget();
        };
    }

    private void OnDragBarMouseDown(object? sender, MouseEventArgs e)
    {
        if (e.Button == MouseButtons.Left)
        {
            NativeMethods.ReleaseCapture();
            NativeMethods.SendMessage(Handle, NativeMethods.WM_NCLBUTTONDOWN,
                NativeMethods.HTCAPTION, IntPtr.Zero);
        }
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == NativeMethods.WM_NCHITTEST)
        {
            base.WndProc(ref m);
            int lo = (int)m.LParam;
            int x = (short)(lo & 0xFFFF);
            int y = (short)((lo >> 16) & 0xFFFF);
            Point p = PointToClient(new Point(x, y));
            if (p.Y >= 0 && p.Y < DragBarHeight)
                m.Result = (IntPtr)NativeMethods.HTCAPTION;
            return;
        }
        base.WndProc(ref m);
    }

    public void ShowWidget()
    {
        if (!initialized)
        {
            if (!initStarted)
            {
                initStarted = true;
                BeginInitAsync();
            }
            pendingShow = true;
            return;
        }
        pendingShow = false;
        Show();
    }

    private async void BeginInitAsync()
    {
        try
        {
            var env = await UiPaths.CreateEnvironment();
            var ctrlOpts = env.CreateCoreWebView2ControllerOptions();
            ctrlOpts.DefaultBackgroundColor = Color.Transparent;
            await webView.EnsureCoreWebView2Async(env, ctrlOpts);

            webView.CoreWebView2.WebMessageReceived += OnWebMessage;
            string? ui = UiPaths.FindUiFile("widget.html");
            if (ui is not null)
                webView.CoreWebView2.Navigate(new Uri(ui).AbsoluteUri);

            initialized = true;
            if (pendingShow)
            {
                pendingShow = false;
                Show();
            }
        }
        catch
        {
            // WebView2 не поднялся — виджет не показываем (пустых чёрных окон нет).
            initStarted = false;
            pendingShow = false;
        }
    }

    private void OnWebMessage(object? sender, CoreWebView2WebMessageReceivedEventArgs e)
    {
        string msg = e.TryGetWebMessageAsString();
        if (msg.Contains("close_widget") || msg.Contains("hide-widget")) HideWidget();
        else if (msg.Contains("show-main")) owner.ShowMainWindow();
    }

    public void HideWidget()
    {
        Hide();
    }

    public void ForceClose()
    {
        Hide();
        Close();
    }
}
