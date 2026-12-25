# ⚡ WattLedger

**Энергетический учёт ПК: кВт·ч, рубли, потери БП** — Windows 10/11 x64.

WattLedger измеряет энергопотребление компьютера по реальным датчикам, переводит его
из DC в AC с учётом КПД блока питания и ведёт финансовый учёт: накопленные кВт·ч и
рубли за день, месяц и год. Накопление живёт в фоновой службе — закрыть окно можно,
счётчики не сбросятся.

📄 **Страница программы и скачивание:** https://KrabovbereT.github.io/wattledger/
🖥 **Скачать установщик:** [последний релиз](https://github.com/KrabovbereT/wattledger/releases/latest)

## Возможности

- **Автоопределение железа на любом ПК** — CPU Intel/AMD, GPU AMD/NVIDIA/Intel
  (включая ноутбуки iGPU + dGPU), плата, память DDR4/DDR5, диски NVMe/SATA/HDD,
  сеть, мониторы (SMBIOS/DMI, CPUID, PCI/SetupAPI, WMI).
- **Реальные датчики** — PDH (загрузка и частота CPU по ядрам, GPU Engine, диски,
  сеть), DXGI (память GPU), AMD ADL2/ADLX, NVIDIA NVML, Intel IGCL, LHM.
  Если датчик недоступен — честная оценка с пометкой `estimate`, без выдуманных цифр.
- **Баланс DC → AC** — КПД БП (80+ White…Titanium), потери на нагрев в Вт, ₽/час, ₽/год.
- **Энергоучёт и история** — кВт·ч и ₽ в реальном времени; сегодня/месяц/год в SQLite;
  тарифы: одноставочный и зоны суток Т1/Т2/Т3.
- **Прозрачный виджет** — поверх окон или закреплён на обоях (WorkerW), позиция
  запоминается; иконка в трее; uptime ПК в шапке и на виджете.
- **Фоновая служба** `WattLedgerService` (LocalSystem, автозапуск) — телеметрия и
  накопление идут независимо от окна; WebSocket только `127.0.0.1:8765`.

## Установка

1. Скачайте `WattLedger-Setup-v<версия>-x64.exe` из [релизов](https://github.com/KrabovbereT/wattledger/releases/latest).
2. Запустите от администратора (появится окно Changelog).
3. Служба `WattLedgerService` установится и запустится автоматически.
4. Ярлык «WattLedger» — в меню «Пуск».

**Требования:** Windows 10/11 x64, WebView2 Runtime (обычно уже в системе),
права администратора, ~50–100 МБ на диске.

## Сборка из исходников

```powershell
cargo build --release                       # target\release\wattledger-*.exe
& 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe' installer\WattLedger.iss
```

Версия — в `version.txt`; сборочный скрипт — в `scripts\`.

## Документация

- [Полная презентация (HTML)](docs/presentation.html) · [текстовая версия](docs/PRESENTATION.md)
- [CHANGELOG](docs/CHANGELOG.md)
- [SPEC.md](SPEC.md) — требования, [PLAN.md](PLAN.md) — план работ

## Лицензия

[MIT](LICENSE) © krabov_beret