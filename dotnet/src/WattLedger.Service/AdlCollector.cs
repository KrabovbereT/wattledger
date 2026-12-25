using System.Runtime.InteropServices;

namespace WattLedger.Service;

/// <summary>
/// Клиент AMD ADL SDK (C:\Windows\System32\atiadlxx.dll) для GPU-сенсоров.
/// Структуры и константы сверены с vendor/adl (adl_structures.h, adl_defines.h) и Rust-референсом sensors/adl.rs.
/// Источник мощности GPU — PMLog BOARD_POWER(73); ASIC_POWER(23) на RX 7800 XT не поддерживается драйвером.
/// </summary>
public sealed class AdlCollector : IDisposable
{
    const string Dll = @"C:\Windows\System32\atiadlxx.dll";
    const int AdlOk = 0;
    public const int MaxSensors = 256;
    public const int PmlogTempEdge = 8;
    public const int PmlogActivityGfx = 19;
    public const int PmlogAsicPower = 23;
    public const int PmlogBoardPower = 73;
    public const int PmlogClkGfx = 1;
    public const int PmlogClkMem = 2;
    public const int PmlogFanRpm = 14;
    public const int PmlogFanPct = 15;
    public const int PmlogGfxVoltage = 21;

    [StructLayout(LayoutKind.Sequential)]
    struct AdlSingleSensorData
    {
        public int supported;
        public int value;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct AdlPmlogDataOutput
    {
        public int size;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = MaxSensors)]
        public AdlSingleSensorData[] sensors;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct AdlAdapterInfo
    {
        public int i_size;
        public int i_adapter_index;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_udid;
        public int i_bus_number;
        public int i_device_number;
        public int i_function_number;
        public int i_vendor_id;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_adapter_name;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_display_name;
        public int i_present;
        public int i_exist;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_driver_path;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_driver_path_ext;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)] public byte[] str_pnp_string;
        public int ios_display_index;
    }

    [UnmanagedFunctionPointer(CallingConvention.StdCall)]
    delegate IntPtr AdlMallocCallback(int iSize);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_Main_Control_Create(AdlMallocCallback callback, int iEnableLogging, out IntPtr context);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_Adapter_NumberOfAdapters_Get(IntPtr context, out int count);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_Adapter_AdapterInfo_Get(IntPtr context, IntPtr info, int inputSize);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_Adapter_Active_Get(IntPtr context, int index, out int active);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_New_QueryPMLogData_Get(IntPtr context, int index, out AdlPmlogDataOutput output);

    [DllImport(Dll, CallingConvention = CallingConvention.StdCall)]
    static extern int ADL2_Overdrive6_CurrentPower_Get(IntPtr context, int index, int powerType, out int value);

    IntPtr ctx;
    AdlMallocCallback? keep; // делегат держим живым
    int adapterIndex = -1;
    public string Status { get; private set; } = "not-loaded";
    public string DisplayName { get; private set; } = "";
    public int LastCode { get; private set; } = -1;

    static IntPtr AdlMalloc(int iSize) => iSize <= 0 ? IntPtr.Zero : Marshal.AllocHGlobal(iSize);

    public AdlCollector()
    {
        keep = AdlMalloc;
        int code = ADL2_Main_Control_Create(keep, 1, out ctx);
        LastCode = code;
        if (code != AdlOk) { Status = "create-fail"; return; }

        int count;
        code = ADL2_Adapter_NumberOfAdapters_Get(ctx, out count);
        LastCode = code;
        if (code != AdlOk || count <= 0) { Status = "enum-fail"; return; }

        int es = Marshal.SizeOf<AdlAdapterInfo>();
        IntPtr buf = Marshal.AllocHGlobal(count * es);
        code = ADL2_Adapter_AdapterInfo_Get(ctx, buf, count * es);
        LastCode = code;
        if (code == AdlOk)
        {
            for (int i = 0; i < count; i++)
            {
                var info = Marshal.PtrToStructure<AdlAdapterInfo>(buf + i * es);
                int active;
                int c = ADL2_Adapter_Active_Get(ctx, info.i_adapter_index, out active);
                if (c == AdlOk && active == 1)
                {
                    adapterIndex = info.i_adapter_index;
                    DisplayName = Str(info.str_display_name);
                    break;
                }
            }
        }
        Marshal.FreeHGlobal(buf);
        Status = adapterIndex >= 0 ? "active" : "no-active";
    }

    static string Str(byte[] bytes)
    {
        int end = Array.IndexOf(bytes, (byte)0);
        if (end < 0) end = bytes.Length;
        return System.Text.Encoding.UTF8.GetString(bytes, 0, end);
    }

    /// <summary>Снимок ADL PMLog. null, если сенсоры недоступны. Возвращает board_w (73) и asic_w (23, часто unsupported).</summary>
    public AdlReading? Read()
    {
        if (adapterIndex < 0) return null;
        var outp = new AdlPmlogDataOutput
        {
            size = Marshal.SizeOf<AdlPmlogDataOutput>(),
            sensors = new AdlSingleSensorData[MaxSensors]
        };
        int code = ADL2_New_QueryPMLogData_Get(ctx, adapterIndex, out outp);
        LastCode = code;
        if (code != AdlOk) return null;

        double? Get(int idx) => outp.sensors[idx].supported != 0 ? outp.sensors[idx].value : null;

        double? board = Get(PmlogBoardPower);
        double? asic = Get(PmlogAsicPower);
        double temp = Get(PmlogTempEdge) ?? 0.0;
        double load = Get(PmlogActivityGfx) ?? 0.0;
        double core = Get(PmlogClkGfx) ?? 0.0;
        double mem = Get(PmlogClkMem) ?? 0.0;
        double volt = (Get(PmlogGfxVoltage) ?? 0.0) / 1000.0;
        double fan = Get(PmlogFanRpm) ?? Get(PmlogFanPct) ?? 0.0;

        bool any = board.HasValue || asic.HasValue
            || outp.sensors[PmlogTempEdge].supported != 0
            || outp.sensors[PmlogActivityGfx].supported != 0
            || outp.sensors[PmlogClkGfx].supported != 0
            || outp.sensors[PmlogClkMem].supported != 0;
        if (!any) return null;

        return new AdlReading(
            board ?? asic ?? 0.0,
            board, asic,
            temp, load, core, mem, volt, fan);
    }

    public double? Od6Power()
    {
        if (adapterIndex < 0) return null;
        int raw;
        int code = ADL2_Overdrive6_CurrentPower_Get(ctx, adapterIndex, 0, out raw);
        LastCode = code;
        if (code == AdlOk && raw > 0) return raw / 256.0;
        return null;
    }

    public void Dispose()
    {
        // ADL2_Main_Control_Destroy требует callback-деструктора; при завершении процесса ADL освобождает сам.
        keep = null;
        ctx = IntPtr.Zero;
    }
}

public readonly record struct AdlReading(
    double BoardW, double? BoardRaw, double? AsicRaw,
    double TempC, double LoadPct, double CoreMhz, double MemMhz, double VoltV, double FanRpm);
