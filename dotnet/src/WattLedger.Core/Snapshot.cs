using System.Text.Json;
using System.Text.Json.Serialization;

namespace WattLedger.Core;

/// <summary>
/// Снимок для WebSocket-контракта: Telemetry (flatten) + итоги дня и подписи источников.
/// Порядок полей JSON: ts, cpu, gpu, ram_w, disks_w, nic_w, board_w, psu_eff, ext_w,
/// ac_w, dc_w, kwh_total, day_kwh, day_rub, price_rub_kwh, cpu_source, gpu_source.
/// </summary>
[JsonConverter(typeof(SnapshotJsonConverter))]
public sealed class Snapshot
{
    /// Плоско сериализуется как поля телеметрии (serde flatten).
    public Telemetry Telemetry { get; set; } = new();

    public double KwhTotal { get; set; }
    public double DayKwh { get; set; }
    public double DayRub { get; set; }
    public double PriceRubKwh { get; set; }

    /// Русская подпись источника CPU (cpu_source_label).
    public string CpuSource { get; set; } = "";

    /// Русская подпись источника GPU (первая карта; "GPU не обнаружен" при пустом списке).
    public string GpuSource { get; set; } = "";

    /// Подпись источника CPU для снимка.
    public static string CpuSourceLabelOf(Telemetry t) => Model.CpuSourceLabel(t.Cpu.Source);

    /// Подпись источника GPU: первая карта → label_ru, нет карт → "GPU не обнаружен".
    public static string GpuSourceLabelOf(Telemetry t)
        => t.Gpu.Count > 0 ? Model.GpuSourceLabel(t.Gpu[0].Source) : "GPU не обнаружен";
}

/// <summary>
/// Сериализация снимка в плоский JSON в Rust-формате (serde_json ryu),
/// имена и порядок полей — как в Rust serde.
/// </summary>
public sealed class SnapshotJsonConverter : JsonConverter<Snapshot>
{
    public override Snapshot Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        var s = new Snapshot();
        var t = new Telemetry();
        reader.Read(); // StartObject
        while (reader.Read())
        {
            if (reader.TokenType == JsonTokenType.EndObject)
            {
                s.Telemetry = t;
                return s;
            }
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
                case "kwh_total": s.KwhTotal = reader.GetDouble(); break;
                case "day_kwh": s.DayKwh = reader.GetDouble(); break;
                case "day_rub": s.DayRub = reader.GetDouble(); break;
                case "price_rub_kwh": s.PriceRubKwh = reader.GetDouble(); break;
                case "cpu_source": s.CpuSource = reader.GetString()!; break;
                case "gpu_source": s.GpuSource = reader.GetString()!; break;
            }
        }
        s.Telemetry = t;
        return s;
    }

    public override void Write(Utf8JsonWriter writer, Snapshot value, JsonSerializerOptions options)
    {
        writer.WriteStartObject();
        TelemetryJsonConverter.WriteFields(writer, value.Telemetry);
        RustFormat.WriteNumber(writer, "kwh_total", value.KwhTotal);
        RustFormat.WriteNumber(writer, "day_kwh", value.DayKwh);
        RustFormat.WriteNumber(writer, "day_rub", value.DayRub);
        RustFormat.WriteNumber(writer, "price_rub_kwh", value.PriceRubKwh);
        writer.WriteString("cpu_source", value.CpuSource);
        writer.WriteString("gpu_source", value.GpuSource);
        writer.WriteEndObject();
    }
}
