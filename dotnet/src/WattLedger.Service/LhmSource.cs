using LibreHardwareMonitor.Hardware;

namespace WattLedger.Service;

/// <summary>Показания CPU из LibreHardwareMonitor (PawnIO/SMU).</summary>
public readonly record struct LhmCpu(double PackageW, double TempC, double LoadPct, double FreqMhz);

/// <summary>Показания GPU из LibreHardwareMonitor.</summary>
public readonly record struct LhmGpu(
    double PackageW, double CoreTempC, double MemTempC, double HotSpotC,
    double LoadPct, double CoreMhz, double MemMhz, double VoltV, double FanRpm);

/// <summary>Показания памяти из LibreHardwareMonitor.</summary>
public readonly record struct LhmMemory(
    double PowerW,
    double TempC,
    string Name);

public readonly record struct LhmMemoryReadings(
    double TotalPowerW,
    double TotalTempC,
    int Channels,
    string Detail);

/// <summary>
/// Источник LibreHardwareMonitor: CPU (Power|Package, Temperature|Core (Tctl/Tdie),
/// Load|CPU Total, Clock|Cores (Average)) и GPU AMD (Power|GPU Package,
/// Temperature|GPU Core / GPU Memory, Load|GPU Core, Clock|GPU Core / GPU Memory).
/// Имена сенсоров сверены с Сондой (probe_out2..6) на AMD Ryzen 7 5800X + RX 7800 XT.
/// </summary>
public sealed class LhmSource : IDisposable
{
    Computer computer = new()
    {
        IsCpuEnabled = true,
        IsGpuEnabled = true,
        IsMemoryEnabled = true,
        IsMotherboardEnabled = false,
        IsControllerEnabled = false,
        IsNetworkEnabled = false,
        IsStorageEnabled = false,
    };

    IHardware? cpu;
    IHardware? gpu;
    IHardware[]? memory;

    public string CpuName { get; private set; } = "";
    public string GpuName { get; private set; } = "";
    public string MemoryDetail { get; private set; } = "";
    public bool HasCpu => cpu != null;
    public bool HasGpu => gpu != null;
    public bool HasMemory => memory != null && memory.Length > 0;

    public LhmSource()
    {
        computer.Open();
        var memList = new List<IHardware>();
        foreach (var hw in computer.Hardware)
        {
            string t = hw.HardwareType.ToString();
            if (cpu == null && t == "Cpu")
            {
                cpu = hw;
                CpuName = hw.Name;
            }
            else if (gpu == null && t == "GpuAmd")
            {
                gpu = hw;
                GpuName = hw.Name;
            }
            else if (t == "Memory")
            {
                memList.Add(hw);
            }
        }
        memory = memList.Count > 0 ? memList.ToArray() : null;
        if (memory != null && memory.Length > 0)
        {
            var parts = new List<string>();
            foreach (var m in memory)
            {
                parts.Add(m.Name);
                // Собираем информацию о сенсорах
                foreach (var s in m.Sensors)
                {
                    if (s.SensorType == SensorType.Data && s.Name.Contains("Capacity", StringComparison.OrdinalIgnoreCase))
                        parts.Add(s.Name + ": " + s.Value);
                }
            }
            MemoryDetail = string.Join(" | ", parts);
        }
    }

    /// <summary>Переснять значения сенсоров.</summary>
    static double Get(IHardware hw, string sensorType, string name)
    {
        foreach (var s in hw.Sensors)
        {
            if (s.SensorType.ToString() == sensorType && s.Name == name && s.Value > 0f)
                return (double)s.Value;
        }
        return double.NaN;
    }

    public LhmCpu Cpu()
    {
        if (cpu == null) return default;
        cpu.Update();
        double power = Get(cpu, "Power", "Package");
        double temp = Get(cpu, "Temperature", "Core (Tctl/Tdie)");
        if (double.IsNaN(temp)) temp = Get(cpu, "Temperature", "CCD1 (Tdie)");
        double load = Get(cpu, "Load", "CPU Total");
        double freq = Get(cpu, "Clock", "Cores (Average)");
        return new LhmCpu(
            double.IsNaN(power) ? 0.0 : power,
            double.IsNaN(temp) ? 0.0 : temp,
            double.IsNaN(load) ? 0.0 : load,
            double.IsNaN(freq) ? 0.0 : freq);
    }

    public LhmGpu Gpu()
    {
        if (gpu == null) return default;
        gpu.Update();
        return new LhmGpu(
            Get(gpu, "Power", "GPU Package"),
            Get(gpu, "Temperature", "GPU Core"),
            Get(gpu, "Temperature", "GPU Memory"),
            Get(gpu, "Temperature", "GPU Hot Spot"),
            Get(gpu, "Load", "GPU Core"),
            Get(gpu, "Clock", "GPU Core"),
            Get(gpu, "Clock", "GPU Memory"),
            Get(gpu, "Voltage", "GPU Core"),
            Get(gpu, "Fan", "GPU Fan"));
    }

    /// <summary>Чтение сенсоров памяти: мощность (Power|DIMMs) и температура.</summary>
    public LhmMemoryReadings Memory()
    {
        if (memory == null || memory.Length == 0)
            return new LhmMemoryReadings(0.0, 0.0, 0, "Память не обнаружена");

        double totalPower = 0.0;
        double maxTemp = 0.0;
        int channels = 0;
        var dimmNames = new List<string>();
        var allSensors = new List<string>();

        foreach (var hw in memory)
        {
            hw.Update();
            foreach (var s in hw.Sensors)
            {
                allSensors.Add(s.Name + " (" + s.SensorType + ": " + (s.Value?.ToString() ?? "null") + ")");
                // Power|DIMMs A, Power|DIMMs B и т.д.
                if (s.SensorType == SensorType.Power && s.Value.HasValue && s.Value.Value > 0f)
                {
                    totalPower += (double)s.Value;
                    dimmNames.Add(s.Name);
                }
                // Data-сенсоры тоже могут содержать мощность
                if (s.SensorType == SensorType.Data && s.Name.Contains("Power", StringComparison.OrdinalIgnoreCase) && s.Value.HasValue && s.Value.Value > 0f)
                {
                    totalPower += (double)s.Value;
                    dimmNames.Add(s.Name);
                }
                if (s.SensorType == SensorType.Temperature && s.Value.HasValue && s.Value.Value > 0f)
                {
                    double t = (double)s.Value;
                    if (t > maxTemp) maxTemp = t;
                }
            }
            // Определяем каналы по количеству DIMM-сенсоров
            var dimmSensors = hw.Sensors.Where(s => s.SensorType == SensorType.Power && s.Name.Contains("DIMM", StringComparison.OrdinalIgnoreCase)).ToList();
            if (dimmSensors.Count > 0)
            {
                channels = dimmSensors.Count;
            }
        }

        string detail = dimmNames.Count > 0
            ? string.Join(", ", dimmNames)
            : (MemoryDetail ?? "Память обнаружена, но сенсоры мощности недоступны");

        // Для отладки: если мощность не найдена, запишем все сенсоры
        if (totalPower == 0.0 && allSensors.Count > 0)
        {
            detail += " | Сенсоры: " + string.Join("; ", allSensors.Take(10));
        }

        return new LhmMemoryReadings(totalPower, maxTemp, channels, detail);
    }

    public void Dispose() => computer.Close();
}
