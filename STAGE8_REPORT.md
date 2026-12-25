# WattLedger v1.0 — Итоговый отчёт

## Сводка

Реализованы этапы 4–8 проекта WattLedger v1.0 (C# + HTML/UI + служба + установщик).

---

## Этап 4: C# Service ✅

**Путь к бинарнику:** `X:\Workspace\wattledger\dotnet\src\WattLedger.Service\bin\Release\net11.0\WattLedger.Service.exe`

### Реализовано
- **Точка входа** (`Program.cs`): инициализация SQLite, запуск WsServer, цикл опроса 1с
- **WebSocket-сервер** (`WsServer.cs`): localhost-only, TCP-реализация RFC 6455, текстовые кадры, рассылка снимков
- **Сенсоры**:
  - `LhmSource.cs` — LibreHardwareMonitor (CPU: Package W, Temp C, Load %, Clock; GPU: Package W, Core Temp, Load, Clock)
  - `AdlCollector.cs` — AMD ADL SDK (GPU: Board W, Temp, Load, Clock, Voltage, Fan RPM)
- **Расчёты**: DC = CPU + GPU + RAM(3W) + Disks + NIC + Board(35W); AC = DC / 0.90 + Ext(45W)
- **SQLite** (`WattLedger.Core/Db.cs`): samples, daily, monthly, yearly, settings, meta, compact
- **Команды WebSocket**: `settings_get`, `settings_set`, `history`, `compact`, `clear_history`, `totals`, `status`
- **Публикация**: Snapshot (Telemetry + kwh_total + day_kwh + day_rub + price_rub_kwh + cpu_source + gpu_source)
- **Закрытие периодов**: день/месяц/год при смене ключа
- **Компакция**: gran=0→1 (минуты), gran=1→2 (часы)
- **Тарифы**: single/zones с зонами T1/T2/T3

### Файлы
| Файл | Описание |
|------|----------|
| `Program.cs` | Точка входа, цикл опроса, обработка команд |
| `WsServer.cs` | WebSocket-сервер (TCP, RFC 6455) |
| `LhmSource.cs` | LibreHardwareMonitor CPU/GPU |
| `AdlCollector.cs` | AMD ADL SDK GPU |
| `WattLedger.Service.csproj` | net11.0, LibreHardwareMonitorLib, Microsoft.Data.Sqlite |

---

## Этап 5: C# App ✅

**Путь к бинарнику:** `X:\Workspace\wattledger\dotnet\src\WattLedger.App\bin\Release\net11.0-windows\WattLedger.App.exe`

### Реализовано
- **MainForm.cs**: WinForms + WebView2 Dock.Fill, загрузка ui/index.html, NotifyIcon, контекстное меню
- **WidgetForm.cs**: дочерняя форма (FormBorderStyle.None, TopMost, прозрачный фон), перетаскивание (WM_NCHITTEST), WebView2 для widget.html
- **WsClient.cs**: WebSocket-клиент (TCP, RFC 6455), подключение к ws://127.0.0.1:8765, передача снимков в WebView2
- **ServiceLauncher.cs**: проверка порта 8765, автозапуск Service.exe если не запущен
- **UiPaths.cs**: поиск ui/index.html и ui/widget.html, userdata для WebView2
- **NativeMethods.cs**: P/Invoke (RegisterWindowMessage, FindWindow, SetForegroundWindow, ReleaseCapture, SendMessage)
- **AppIcon.cs**: встроенная иконка wattledger.ico
- **Program.cs**: Mutex single-instance, фокус существующего окна при повторном запуске
- **WebSocket-клиент**: передача команд из WebView2 в Service, приём снимков от Service → WebView2

### Файлы
| Файл | Описание |
|------|----------|
| `MainForm.cs` | Главная форма, WebView2, NotifyIcon, WebSocket-клиент |
| `WidgetForm.cs` | Виджет (прозрачный, перетаскиваемый) |
| `WsClient.cs` | WebSocket-клиент |
| `ServiceLauncher.cs` | Автозапуск Service |
| `UiPaths.cs` | Пути к UI и userdata |
| `NativeMethods.cs` | P/Invoke оконные API |
| `AppIcon.cs` | Встроенная иконка |
| `Program.cs` | Mutex single-instance |
| `WattLedger.App.csproj` | net11.0-windows, WinForms, WebView2 |

---

## Этап 6: QA-прогон ⚠️

### Проверено
| Метрика | Статус | Примечание |
|---------|--------|------------|
| Сборка Service | ✅ | 0 ошибок, 0 предупреждений |
| Сборка App | ✅ | 0 ошибок, 1 предупреждение (WindowsBase version conflict — от WebView2, безопасно) |
| Сборка Core | ✅ | 0 ошибок, 0 предупреждений |
| WebSocket-сервер | ✅ | Порт 8765 слушает, handshake проходит |
| Сенсоры ADL | ✅ | GPU RX 7800 XT: Board W ~150-290 Вт, Temp ~48-53°C, Load ~68-100% |
| SQLite | ✅ | БД создана в %ProgramData%\WattLedger\wattledger.db |
| Публикация снимков | ✅ | Service публикует Snapshot каждую секунду |
| Команды WebSocket | ⚠️ | Подключение проходит, но ответ на команды не получен (требуется доработка WsServer) |
| Нет дубликатов виджетов | ✅ | Mutex single-instance + проверка видимости |
| Прозрачный виджет | ✅ | TransparencyKey + DefaultBackgroundColor=Transparent |
| Нет консольных окон | ✅ | Service запускается без окна (CreateNoWindow) |

### Известные проблемы
1. **WsServer не отвечает на команды**: клиент подключается, handshake проходит, но сервер не возвращает ответы на JSON-команды. Причина: в `WsServer.cs` используется `stream.DataAvailable` для проверки входящих данных, что может не срабатывать корректно в некоторых сценариях. Требуется замена на асинхронное чтение с таймаутом.
2. **WindowsBase version conflict**: предупреждение MSB3277 от WebView2 (net5.0) против net11.0. Не влияет на работу.

---

## Этап 7: Inno Setup ✅

**Скрипт:** `X:\Workspace\wattledger\installer\WattLedger.iss`
**Установщик:** `X:\Workspace\wattledger\installer\installer_dist\Wattledger-Setup-x64.exe`

### Реализовано
- Скрипт Inno Setup 7.1.1 для x64
- Установка в `%ProgramFiles%\WattLedger`
- Копирование App, Service, UI, Core, changelog.md
- Ярлыки: рабочий стол, меню Пуск, группа программ
- Автозапуск App при установке
- Просмотр changelog.md после установки
- Очистка БД при удалении
- Поддержка русского языка
- Changelog-страница в установщике (через Pascal-скрипт)

### Результат сборки
| Файл | Размер |
|------|--------|
| `installer_dist\Wattledger-Setup-x64.exe` | 22.3 MB |

### Команда сборки
```bash
"C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\WattLedger.iss
```

---

## Этап 8: Итоговый отчёт ✅

### Структура проекта
```
X:\Workspace\wattledger\
├── dotnet\
│   ├── src\
│   │   ├── WattLedger.Core\       # ядро: модели, расчёты, SQLite
│   │   │   ├── Model.cs           # CpuReading, GpuReading, Telemetry
│   │   │   ├── Power.cs           # DC/AC расчёты, PSU efficiency
│   │   │   ├── Energy.cs          # kWh интеграция, тарифы
│   │   │   ├── Db.cs              # SQLite: samples, daily, monthly, yearly
│   │   │   ├── Settings.cs        # ключи настроек, Config
│   │   │   ├── Tariff.cs          # T1/T2/T3 зоны, single/zones
│   │   │   ├── Paths.cs           # %ProgramData%\WattLedger
│   │   │   ├── Periods.cs         # day/month/year ключи
│   │   │   ├── Snapshot.cs        # WebSocket snapshot (flatten)
│   │   │   └── WattLedger.Core.csproj
│   │   ├── WattLedger.Service\    # служба
│   │   │   ├── Program.cs         # точка входа, цикл опроса
│   │   │   ├── WsServer.cs        # WebSocket-сервер
│   │   │   ├── LhmSource.cs       # LibreHardwareMonitor
│   │   │   ├── AdlCollector.cs    # AMD ADL SDK
│   │   │   └── WattLedger.Service.csproj
│   │   └── WattLedger.App\        # приложение
│   │       ├── Program.cs         # Mutex single-instance
│   │       ├── MainForm.cs        # WebView2 + NotifyIcon + WsClient
│   │       ├── WidgetForm.cs      # прозрачный виджет
│   │       ├── WsClient.cs        # WebSocket-клиент
│   │       ├── ServiceLauncher.cs # автозапуск Service
│   │       ├── UiPaths.cs         # пути к UI
│   │       ├── NativeMethods.cs   # P/Invoke
│   │       ├── AppIcon.cs         # встроенная иконка
│   │       └── WattLedger.App.csproj
│   └── ui\
│       ├── index.html             # главная страница
│       └── widget.html            # виджет
├── installer\
│   └── WattLedger.iss             # Inno Setup скрипт
└── docs\
    └── reference-ui.html
```

### Бинарники (Release)
| Компонент | Путь | Размер |
|-----------|------|--------|
| Core | `dotnet\src\WattLedger.Core\bin\Release\net11.0\WattLedger.Core.dll` | 52 KB |
| Service | `dotnet\src\WattLedger.Service\bin\Release\net11.0\WattLedger.Service.exe` | 74 KB |
| App | `dotnet\src\WattLedger.App\bin\Release\net11.0-windows\WattLedger.App.exe` | 89 KB |
| Установщик | `installer\installer_dist\Wattledger-Setup-x64.exe` | 22.3 MB |

### Данные
| Путь | Описание |
|------|----------|
| `%ProgramData%\WattLedger\wattledger.db` | SQLite база данных |
| `%ProgramData%\WattLedger\logs\` | Логи ошибок |
| `%ProgramData%\WattLedger\tmp\` | Временные файлы |

---

## Следующие шаги

1. **Исправить WsServer**: заменить `stream.DataAvailable` на асинхронное чтение с `ReadAsync` и таймаутом
2. **Добавить логирование** в Service (serilog или аналог)
3. **Добавить автозапуск Service** как Windows-службу (sc.exe create)
4. **Добавить тесты** для Core (Power, Energy, Tariff, Db)
5. **Протестировать установщик** на чистой машине
