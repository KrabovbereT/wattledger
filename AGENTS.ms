# AGENTS.ms — рабочие правила проекта WattLedger

Все рассуждения и ответы — строго на русском языке. Файлы править точечно; перед правкой
читать текущее содержимое файла. В начале работы читать `SPEC.md`, `PLAN.md`, `PROGRESS.md`.

## Сборка и тесты
- Корень workspace: `X:\Strata\Workspace\wattledger`. Сборка: `cargo build --release`
  (релизные бинарники: `target\release\wattledger-app.exe`, `target\release\wattledger-service.exe`).
- Тесты: `cargo test --workspace` (ожидаемо 28/28 в core). Сборка должна оставаться без предупреждений.
- UI: `ui/index.html` самодостаточен; виджет — тот же файл с query `?mode=widget`.
  Приложение грузит UI так: каталог `ui\` рядом с exe (установка), иначе путь от корня
  репозитория (dev-сборка в `target\*`). Правка UI в репозитории подхватывается dev-сборкой
  сразу; установленной копией — только после переустановки.

## Запуск
- Dev: `target\release\wattledger-app.exe` (или debug); виджет отдельно: `--widget`.
- Установка: `C:\Program Files\WattLedger\wattledger-app.exe`; при старте Windows — с `--boot`
  (Run-ключ: главное окно скрыто в трее, виджет восстанавливает позицию и закреплённость).
- Служба: Windows-служба `WattLedgerService` (AUTO_START, WebSocket 127.0.0.1:8765);
  если её нет, приложение поднимает соседний `wattledger-service.exe` само (ensure_service).
- IPC-команды (HTTP-beacon): `GET http://127.0.0.1:47654/c?m=<cmd>` — главный процесс,
  `47655` — виджет; `m=state` — read-only (видимость виджета). Команды: `pin-widget`,
  `unpin-widget`, `show-main`, `hide-widget`, `exit` и т.д. (см. `parse_cmd` в main.rs).

## Установщик (правило релизов)
1. `cargo build --release`.
2. Поднять версию: `Cargo.toml` (workspace), `#define MyAppVersion` в `installer\WattLedger.iss`.
3. Описать изменения с предыдущей версии в корневом `CHANGELOG.md` и `installer/changelog.md`
   (его установщик показывает при установке).
4. `ISCC installer\WattLedger.iss` (Inno Setup 6: `C:\Program Files (x86)\Inno Setup 6\ISCC.exe`);
   результат — `installer\installer_dist\Wattledger-Setup-x64.exe`.
5. ВНИМАНИЕ: файлы впекаются в Setup на этапе компиляции ISCC. После любой пересборки
   exe/UI заново запускать ISCC, иначе установится старый бинарник.
6. Установка: `Wattledger-Setup-x64.exe /VERYSILENT /NORESTART` от администратора
   (PrepareToInstall сам стопает службу и убивает процессы `wattledger-*`).

## Логи и данные
- `%TEMP%\wattledger_main.log`, `%TEMP%\wattledger_widget.log` — пошаговый лог приложения
  и виджета (пишется через `wlog`); `%TEMP%\wattledger_panic.log` — перехваченные паники.
- Данные: `%ProgramData%\WattLedger\wattledger.db` (SQLite, WAL); состояние виджета:
  `%APPDATA%\WattLedger\widget_pin.txt` (закреплённость), `widget_pos.json` (позиция);
  профиль WebView2: `%LOCALAPPDATA%\WattLedger\WebView2` (НЕ рядом с exe — при запуске без повышения прав запись в Program Files
  запрещена, был panic 0xC0000409, фикс v1.6.1).
- Удалённые машины (WinRM, workgroup): `Enter-PSSession -ComputerName <host>`; для нового
  хоста в TrustedHosts клиента: `Set-Item WSMan:\localhost\Client\TrustedHosts -Value '<host>' -Concatenate -Force`.
- Проверка живости виджета извне: `m=state` на 47655 (`vis`/`hid`). Win32-оконные вызовы
  из sandbox-оболочки недостоверны (другой desktop) — не использовать как доказательство.

## Что НЕЛЬЗЯ делать без явного разрешения заказчика
- Удалять или перерегистрировать службы (`sc delete`, `Remove-*`, правки `binPath`),
  ключи реестра вне кода установщика, файлы чужих программ — даже явные остатки/дубли
  (например, дубль-служба `WattLedger` с debug-путём): только предложить заказчику.
- Убивать процессы и перезапускать машину, кроме согласованного тестового цикла
  `taskkill /F /IM wattledger-app.exe` + перезапуск для проверки сценария автозапуска.
- Менять `SPEC.md` и `PLAN.md` по собственной инициативе (только по задаче заказчика);
  `PROGRESS.md` — дополлять записью сессии после каждой законченной задачи.
- Откатывать изменения в git (`reset --hard`, `clean`, force-push) и коммитить без просьбы.
- Трогать систему защиты (Defender, UAC, брандмауэр), драйверы и параметры железа.
- Писать `HWND_BOTTOM` для видимого виджета и вызывать `DwmSetWindowAttribute(DWMNCRP_DISABLED)`
  — уже проверено: первое прячет окно («моргает и исчезает»), второе ломает прозрачность WebView2.