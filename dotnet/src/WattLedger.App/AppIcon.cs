namespace WattLedger.App;

/// <summary>
/// Иконка WattLedger (сгенерирована из wattledger.rgba, 16/32/48) — ресурс
/// WattLedger.App.wattledger.ico, вшитый в сборку.
/// </summary>
internal static class AppIcon
{
    private const string ResourceName = "WattLedger.App.wattledger.ico";

    public static Icon Load()
    {
        var asm = typeof(AppIcon).Assembly;
        using var stream = asm.GetManifestResourceStream(ResourceName);
        if (stream is not null) return new Icon(stream);
        return SystemIcons.Application;
    }
}
