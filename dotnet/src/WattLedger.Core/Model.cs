using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace WattLedger.Core;

/// <summary>
/// Форматирование чисел как serde_json (ryu shortest, целые с ".0").
/// </summary>
internal static class RustFormat
{
    /// serde_json f64: 0.0 -> "0.0", 46.01 -> "46.01", 279.0 -> "279.0".
    public static string JsonNum(double v)
    {
        string s = v.ToString("R", CultureInfo.InvariantCulture);
        if (!s.Contains('.') && !s.Contains('E') && !s.Contains('e'))
        {
            s += ".0";
        }
        return s;
    }

    /// Rust Display f64: 90.0 -> "90", 3.4 -> "3.4" (для строк settings).
    public static string DisplayNum(double v) => v.ToString("R", CultureInfo.InvariantCulture);

    public static void WriteNumber(Utf8JsonWriter writer, string name, double v)
    {
        writer.WritePropertyName(name);
        writer.WriteRawValue(JsonNum(v));
    }
}

/// <summary>Источник показаний CPU (serde rename_all = lowercase).</summary>
[JsonConverter(typeof(CpuSourceJsonConverter))]
public enum CpuSource
{
    Rapl,
    Smu,
    Windows,
    Estimate,
}

/// <summary>Источник показаний GPU (serde rename_all = lowercase).</summary>
[JsonConverter(typeof(GpuSourceJsonConverter))]
public enum GpuSource
{
    Adl2,
    Nvml,
    Igcl,
    Estimate,
}

/// <summary>Коды (serde rename_all) и русские подписи источников.</summary>
public static class SourceNames
{
    public static string Code(this CpuSource src) => src switch
    {
        CpuSource.Rapl => "rapl",
        CpuSource.Smu => "smu",
        CpuSource.Windows => "windows",
        _ => "estimate",
    };

    /// label_ru источника CPU.
    public static string LabelRu(this CpuSource src) => src switch
    {
        CpuSource.Rapl => "Intel RAPL",
        CpuSource.Smu => "AMD SMU (PawnIO)",
        CpuSource.Windows => "Windows Energy Meter",
        _ => "оценка",
    };

    public static string Code(this GpuSource src) => src switch
    {
        GpuSource.Adl2 => "adl2",
        GpuSource.Nvml => "nvml",
        GpuSource.Igcl => "igcl",
        _ => "estimate",
    };

    /// label_ru источника GPU.
    public static string LabelRu(this GpuSource src) => src switch
    {
        GpuSource.Adl2 => "AMD ADL - плата",
        GpuSource.Nvml => "NVIDIA NVML",
        GpuSource.Igcl => "Intel IGCL",
        _ => "оценка",
    };
}

public sealed class CpuSourceJsonConverter : JsonConverter<CpuSource>
{
    public override CpuSource Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        => reader.GetString() switch
        {
            "rapl" => CpuSource.Rapl,
            "smu" => CpuSource.Smu,
            "windows" => CpuSource.Windows,
            _ => CpuSource.Estimate,
        };

    public override void Write(Utf8JsonWriter writer, CpuSource value, JsonSerializerOptions options)
        => writer.WriteStringValue(value.Code());
}

public sealed class GpuSourceJsonConverter : JsonConverter<GpuSource>
{
    public override GpuSource Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
        => reader.GetString() switch
        {
            "adl2" => GpuSource.Adl2,
            "nvml" => GpuSource.Nvml,
            "igcl" => GpuSource.Igcl,
            _ => GpuSource.Estimate,
        };

    public override void Write(Utf8JsonWriter writer, GpuSource value, JsonSerializerOptions options)
        => writer.WriteStringValue(value.Code());
}

/// <summary>Показания CPU.</summary>
public sealed class CpuReading
{
    [JsonPropertyName("package_w")] public double PackageW { get; set; }
    [JsonPropertyName("temp_c")] public double TempC { get; set; }
    [JsonPropertyName("load_pct")] public double LoadPct { get; set; }
    [JsonPropertyName("freq_ghz")] public double FreqGhz { get; set; }
    [JsonPropertyName("source")] public CpuSource Source { get; set; }
}

/// <summary>Показания одной GPU-карты.</summary>
public sealed class GpuReading
{
    [JsonPropertyName("id")] public uint Id { get; set; }
    [JsonPropertyName("board_w")] public double BoardW { get; set; }
    [JsonPropertyName("temp_c")] public double TempC { get; set; }
    [JsonPropertyName("load_pct")] public double LoadPct { get; set; }
    [JsonPropertyName("core_mhz")] public double CoreMhz { get; set; }
    [JsonPropertyName("mem_mhz")] public double MemMhz { get; set; }
    [JsonPropertyName("volt_v")] public double VoltV { get; set; }
    [JsonPropertyName("fan_rpm")] public double FanRpm { get; set; }
    [JsonPropertyName("source")] public GpuSource Source { get; set; }
}

/// <summary>
/// Снимок телеметрии. Порядок полей объявления = порядок serde-полей.
/// Сериализация — Rust-формат чисел (serde_json ryu).
/// </summary>
[JsonConverter(typeof(TelemetryJsonConverter))]
public sealed class Telemetry
{
    [JsonPropertyName("ts")] public long Ts { get; set; }
    [JsonPropertyName("cpu")] public CpuReading Cpu { get; set; } = new();
    [JsonPropertyName("gpu")] public List<GpuReading> Gpu { get; set; } = new();
    [JsonPropertyName("ram_w")] public double RamW { get; set; }
    [JsonPropertyName("disks_w")] public double DisksW { get; set; }
    [JsonPropertyName("nic_w")] public double NicW { get; set; }
    [JsonPropertyName("board_w")] public double BoardW { get; set; }
    [JsonPropertyName("psu_eff")] public double PsuEff { get; set; } = Power.DefaultPsuEfficiency;
    [JsonPropertyName("ext_w")] public double ExtW { get; set; }
    [JsonPropertyName("ac_w")] public double AcW { get; set; }
    [JsonPropertyName("dc_w")] public double DcW { get; set; }

    /// Сумма board_w всех GPU.
    public double GpuW()
    {
        double sum = 0.0;
        foreach (var g in Gpu) sum += g.BoardW;
        return sum;
    }

    /// DC = CPU + GPU + RAM + Disks + NIC + Board.
    public double ComputeDc() => Model.DcParts(Cpu.PackageW, GpuW(), RamW, DisksW, NicW, BoardW);

    /// AC = DC / PSU_Eff + External.
    public double ComputeAc() => Power.AcWatts(ComputeDc(), PsuEff, ExtW);

    /// Пересчёт dc_w и ac_w из компонентов.
    public void Recalc()
    {
        DcW = ComputeDc();
        AcW = ComputeAc();
    }
}

/// Публичные функции модуля model.rs.
public static class Model
{
    /// dc_parts: cpu + gpu + ram + disks + nic + board.
    public static double DcParts(double cpuW, double gpuW, double ramW, double disksW, double nicW, double boardW)
        => cpuW + gpuW + ramW + disksW + nicW + boardW;

    /// cpu_source_label: русская подпись источника CPU.
    public static string CpuSourceLabel(CpuSource src) => src.LabelRu();

    /// gpu_source_label: русская подпись источника GPU.
    public static string GpuSourceLabel(GpuSource src) => src.LabelRu();
}

/// Запись телеметрии в Rust-формате (serde_json ryu).
public sealed class TelemetryJsonConverter : JsonConverter<Telemetry>
{
    public override Telemetry Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        var t = new Telemetry();
        reader.Read(); // StartObject
        while (reader.Read())
        {
            if (reader.TokenType == JsonTokenType.EndObject) return t;
            string name = reader.GetString()!;
            reader.Read();
            switch (name)
            {
                case "ts": t.Ts = reader.GetInt64(); break;
                case "cpu": t.Cpu = JsonSerializer.Deserialize<CpuReading>(ref reader, options)!; break;
                case "gpu": t.Gpu = JsonSerializer.Deserialize<List<GpuReading>>(ref reader, options)!; break;
                case "ram_w": t.RamW = reader.GetDouble(); break;
                case "disks_w": t.DisksW = reader.GetDouble(); break;
                case "nic_w": t.NicW = reader.GetDouble(); break;
                case "board_w": t.BoardW = reader.GetDouble(); break;
                case "psu_eff": t.PsuEff = reader.GetDouble(); break;
                case "ext_w": t.ExtW = reader.GetDouble(); break;
                case "ac_w": t.AcW = reader.GetDouble(); break;
                case "dc_w": t.DcW = reader.GetDouble(); break;
            }
        }
        return t;
    }

    public override void Write(Utf8JsonWriter writer, Telemetry value, JsonSerializerOptions options)
    {
        writer.WriteStartObject();
        WriteFields(writer, value);
        writer.WriteEndObject();
    }

    /// Поля телеметрии без обрамляющего объекта (для flatten Snapshot).
    public static void WriteFields(Utf8JsonWriter writer, Telemetry t)
    {
        writer.WriteNumber("ts", t.Ts);
        writer.WriteStartObject("cpu");
        RustFormat.WriteNumber(writer, "package_w", t.Cpu.PackageW);
        RustFormat.WriteNumber(writer, "temp_c", t.Cpu.TempC);
        RustFormat.WriteNumber(writer, "load_pct", t.Cpu.LoadPct);
        RustFormat.WriteNumber(writer, "freq_ghz", t.Cpu.FreqGhz);
        writer.WriteString("source", t.Cpu.Source.Code());
        writer.WriteEndObject();

        writer.WriteStartArray("gpu");
        foreach (var g in t.Gpu)
        {
            writer.WriteStartObject();
            writer.WriteNumber("id", (long)g.Id);
            RustFormat.WriteNumber(writer, "board_w", g.BoardW);
            RustFormat.WriteNumber(writer, "temp_c", g.TempC);
            RustFormat.WriteNumber(writer, "load_pct", g.LoadPct);
            RustFormat.WriteNumber(writer, "core_mhz", g.CoreMhz);
            RustFormat.WriteNumber(writer, "mem_mhz", g.MemMhz);
            RustFormat.WriteNumber(writer, "volt_v", g.VoltV);
            RustFormat.WriteNumber(writer, "fan_rpm", g.FanRpm);
            writer.WriteString("source", g.Source.Code());
            writer.WriteEndObject();
        }
        writer.WriteEndArray();

        RustFormat.WriteNumber(writer, "ram_w", t.RamW);
        RustFormat.WriteNumber(writer, "disks_w", t.DisksW);
        RustFormat.WriteNumber(writer, "nic_w", t.NicW);
        RustFormat.WriteNumber(writer, "board_w", t.BoardW);
        RustFormat.WriteNumber(writer, "psu_eff", t.PsuEff);
        RustFormat.WriteNumber(writer, "ext_w", t.ExtW);
        RustFormat.WriteNumber(writer, "ac_w", t.AcW);
        RustFormat.WriteNumber(writer, "dc_w", t.DcW);
    }
}

/// Сенсор компонента для таблицы источников.
public sealed class ComponentSensor
{
    [JsonPropertyName("component")] public string Component { get; set; } = "";
    [JsonPropertyName("sensor")] public string Sensor { get; set; } = "";
    [JsonPropertyName("source_label")] public string SourceLabel { get; set; } = "";
    [JsonPropertyName("is_estimate")] public bool IsEstimate { get; set; }
    [JsonPropertyName("watts")] public double Watts { get; set; }
}
