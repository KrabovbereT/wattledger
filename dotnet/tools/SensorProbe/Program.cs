using System.Globalization;
using LibreHardwareMonitor.Hardware;

CultureInfo.DefaultThreadCurrentCulture = CultureInfo.InvariantCulture;

var computer = new Computer
{
    IsCpuEnabled = true,
    IsGpuEnabled = true,
    IsMemoryEnabled = true,
    IsMotherboardEnabled = true,
    IsControllerEnabled = true,
    IsNetworkEnabled = true,
    IsStorageEnabled = true,
};

Console.WriteLine("=== WattLedger SensorProbe (LibreHardwareMonitorLib) ===");
computer.Open();

for (int round = 0; round < 6; round++)
{
    Console.WriteLine($"--- снимок #{round + 1} {DateTime.Now:HH:mm:ss.fff} ---");
    foreach (var hw in computer.Hardware)
    {
        var ht = hw.HardwareType.ToString();
        if (ht != "Cpu" && !ht.StartsWith("Gpu"))
            continue;
        hw.Update();
        Dump(hw);
    }
    Thread.Sleep(2000);
}

computer.Close();
Console.WriteLine("=== конец ===");

static void Dump(IHardware hw)
{
    Console.WriteLine($"[{hw.HardwareType}] {hw.Name} ({hw.Identifier})");
    foreach (var s in hw.Sensors)
    {
        if (s.Value.HasValue)
            Console.WriteLine($"   {s.SensorType,-11} | {s.Name,-30} | {s.Value.Value,10:0.###} | min {s.Min:0.###} max {s.Max:0.###}");
    }
}
