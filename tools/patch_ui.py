# -*- coding: utf-8 -*-
"""Точечный патч ui/index.html: бренд WattLedger, реальный WS-протокол службы,
режим ?mode=widget, disks_w из службы, null-температуры.
Скрипт печатает только счётчики замен, содержимое файла в вывод не попадает.
"""
import re
import sys

PATH = r"X:\Strata\Workspace\wattledger\ui\index.html"

with open(PATH, "r", encoding="utf-8") as f:
    s = f.read()
orig_len = len(s)
counters = []


def sub(pat, repl, name, count=1, flags=0):
    global s
    new, n = re.subn(pat, repl, s, count=count, flags=flags)
    counters.append((name, n))
    s = new


def lit(old, new, name, count=1):
    global s
    n = s.count(old)
    if n:
        s = s.replace(old, new, count)
        counters.append((name, min(n, count)))
    else:
        counters.append((name, 0))


# ---------- 1. Бренд ----------
sub(r"<title>Argus Power v0\.9\.1[^<]*</title>",
    "<title>WattLedger — учёт кВт·ч и ₽</title>", "title")
sub(r'<span class="title-icon">A</span>\s*Argus Power v0\.9\.1',
    '<span class="title-icon">W</span> WattLedger v1.0', "titlebar")
lit("⚡ Argus Power — из розетки", "⚡ WattLedger — из розетки", "widget-head")
lit("WebSocket к Rust-ядру (argus-core)",
    "WebSocket к Rust-ядру (wattledger-service)", "ws-label")
sub(r"Профиль Argus v0\.9\.1", "Профиль WattLedger v1.0", "profile-label")
lit("argus_power_hist_v4", "wattledger_hist_v1", "storage-key")
lit("Argus", "WattLedger", "brand-rest", count=1000)

# ---------- 2. wsUrl по умолчанию ----------
sub(r"wsUrl:\s*'ws://127\.0\.0\.1:8765/telemetry'",
    "wsUrl: 'ws://127.0.0.1:8765'", "ws-url")

# ---------- 3. Поле состояния для disks_w ----------
sub(r"wsConnected: false,", "wsConnected: false,\nwsDisksW: null,", "state-ws-disks")

# ---------- 4. Хелперы WS перед connectWS ----------
HELPERS = """function wsSend(obj) {
  if (state.ws && state.wsConnected) { try { state.ws.send(JSON.stringify(obj)); } catch (e) {} }
}
function requestHistory() {
  wsSend({ cmd: 'history_list', days: 31, months: 12, years: 3 });
}
function pushSettingsToService() {
  wsSend({ cmd: 'set_config', settings: {
    tariff_single_rub_per_kwh: String(settings.tariff),
    price_t1: String(settings.tariffPeak),
    price_t2: String(settings.tariffNight),
    psu_efficiency_pct: String(Math.round(settings.psuEff * 100)),
    board_vrm_fans_w: String(settings.boardWatts),
    monitor_periphery_w: String(settings.extWatts)
  }});
}
function applyWsConfig(smap) {
  if (!smap) return;
  function num(k) { return parseFloat(smap[k]); }
  var v;
  v = num('tariff_single_rub_per_kwh'); if (isFinite(v) && v > 0) settings.tariff = v;
  v = num('price_t1'); if (isFinite(v) && v > 0) settings.tariffPeak = v;
  v = num('price_t2'); if (isFinite(v) && v > 0) settings.tariffNight = v;
  v = num('psu_efficiency_pct'); if (isFinite(v) && v > 1) settings.psuEff = v / 100;
  v = num('board_vrm_fans_w'); if (isFinite(v) && v > 0) settings.boardWatts = v;
  v = num('monitor_periphery_w'); if (isFinite(v) && v >= 0) settings.extWatts = v;
}
function applyWsMessage(d) {
  if (!d || typeof d !== 'object') return;
  if (d.type === 'history_list') {
    state.hist = {
      days: (d.days || []).map(function (x) { return { date: x.key, kwh: x.kwh, rub: x.rub }; }),
      months: (d.months || []).map(function (x) { return { key: x.key, kwh: x.kwh, rub: x.rub }; }),
      years: (d.years || []).map(function (x) { return { key: x.key, kwh: x.kwh, rub: x.rub }; })
    };
    if (state.hist.days.length) saveHistory();
    if (state.view === 'history') { renderHistory(); }
    renderSidebar();
    return;
  }
  if (d.type === 'config') { applyWsConfig(d.settings); return; }
  if (d.type === 'config_applied' || d.type === 'history' || d.type === 'error') { return; }
  if (d.type) { return; }
  var touched = false;
  if (d.cpu) {
    HW.cpu.watts = Math.round(d.cpu.package_w || 0);
    HW.cpu.load = Math.round(d.cpu.load_pct || 0);
    HW.cpu.freq = +(d.cpu.freq_ghz || 0).toFixed(2);
    HW.cpu.temp = (d.cpu.temp_c === null || d.cpu.temp_c === undefined) ? null : Math.round(d.cpu.temp_c);
    touched = true;
  }
  var g = Array.isArray(d.gpu) ? d.gpu[0] : d.gpu;
  if (g) {
    HW.gpu.watts = Math.round(g.board_w || 0);
    HW.gpu.load = Math.round(g.load_pct || 0);
    HW.gpu.temp = (g.temp_c === null || g.temp_c === undefined) ? null : Math.round(g.temp_c);
    touched = true;
  }
  if (typeof d.ram_w === 'number') { HW.ram.watts = +d.ram_w.toFixed(1); touched = true; }
  if (typeof d.nic_w === 'number') { HW.eth.watts = +d.nic_w.toFixed(1); touched = true; }
  if (typeof d.disks_w === 'number') { state.wsDisksW = d.disks_w; touched = true; }
  if (typeof d.board_w === 'number') { settings.boardWatts = d.board_w; touched = true; }
  if (typeof d.ext_w === 'number') { settings.extWatts = d.ext_w; touched = true; }
  if (typeof d.psu_eff === 'number' && d.psu_eff > 0) {
    settings.psuEff = d.psu_eff > 1 ? d.psu_eff / 100 : d.psu_eff;
    touched = true;
  }
  if (typeof d.day_kwh === 'number') { state.todayKwh = d.day_kwh; touched = true; }
  if (typeof d.price_rub_kwh === 'number' && d.price_rub_kwh > 0) { settings.tariff = d.price_rub_kwh; touched = true; }
  if (touched) { try { updateLiveNumbers(); } catch (e) {} }
}

function connectWS() {"""
sub(r"function connectWS\(\) \{", HELPERS, "ws-helpers", count=1)

# ---------- 5. ws.onmessage под реальный JSON ----------
sub(r"ws\.onmessage = function\(ev\) \{.*?\};",
    "ws.onmessage = function(ev) {\n      var d;\n      try { d = JSON.parse(ev.data); } catch (e) { return; }\n      applyWsMessage(d);\n    };",
    "ws-onmessage", count=1, flags=re.DOTALL)

# ---------- 6. onopen: запрос истории и настроек ----------
sub(r"state\.ws = ws; state\.wsConnected = true;",
    "state.ws = ws; state.wsConnected = true;\n      wsSend({ cmd: 'history_list', days: 31, months: 12, years: 3 });\n      wsSend({ cmd: 'get_config' });",
    "ws-onopen", count=1)

# ---------- 7. init(): режим виджета + connectWS ----------
WIDGET = """function init() {
  if (/[?&]mode=widget/.test(location.search)) {
    document.documentElement.style.background = 'transparent';
    document.body.style.background = 'transparent';
    var wBox = document.querySelector('.window');
    if (wBox) wBox.style.display = 'none';
    var sb = document.querySelector('.statusbar');
    if (sb) sb.style.display = 'none';
    var wp = document.getElementById('widgetPopup');
    if (wp) wp.classList.add('show');
    var st = document.getElementById('widgetStatus');
    if (st) st.textContent = 'WattLedger · виджет';
  }
"""
sub(r"function init\(\) \{", WIDGET, "widget-mode", count=1)

sub(r"(\n\s*)renderSidebar\(\);\n\s*renderMain\(\);\n\s*updateWidget\(totalAcW\(\)\);",
    r"\1connectWS();\n\1renderSidebar();\n\1renderMain();\n\1updateWidget(totalAcW());",
    "init-connectWS", count=1)

# ---------- 8. CSS прозрачного фона для виджета ----------
sub(r"</style>",
    "html.widget-mode, body.widget-mode { background: transparent !important; }\n</style>",
    "widget-css", count=1)

# ---------- 9. Температуры: null -> «— °C» ----------
sub(r"if \(\$\('cpuTempVal'\)\) \$\('cpuTempVal'\)\.textContent = HW\.cpu\.temp \+ ' °C';",
    "if ($('cpuTempVal')) $('cpuTempVal').textContent = (HW.cpu.temp === null ? '— °C' : HW.cpu.temp + ' °C');",
    "cpu-temp-update", count=1)
sub(r"if \(\$\('gpuTempVal'\)\) \$\('gpuTempVal'\)\.textContent = HW\.gpu\.temp \+ ' °C';",
    "if ($('gpuTempVal')) $('gpuTempVal').textContent = (HW.gpu.temp === null ? '— °C' : HW.gpu.temp + ' °C');",
    "gpu-temp-update", count=1)
sub(r"<div class=\"s-val\" id=\"gpuTempVal\">' \+ g\.temp \+ ' °C",
    "<div class=\"s-val\" id=\"gpuTempVal\">' + (g.temp === null ? '— °C' : g.temp + ' °C')",
    "gpu-temp-render", count=1)
sub(r"<div class=\"s-val\" id=\"cpuTempVal\">' \+ c\.temp \+ ' °C",
    "<div class=\"s-val\" id=\"cpuTempVal\">' + (c.temp === null ? '— °C' : c.temp + ' °C')",
    "cpu-temp-render", count=1)
sub(r"HW\.gpu\.load \+ '% ' \+ HW\.gpu\.temp \+ ' °C",
    "HW.gpu.load + '% ' + (HW.gpu.temp === null ? '— °C' : HW.gpu.temp + ' °C')",
    "sidebar-gpu-temp", count=1)

# ---------- 10. disks_w из службы ----------
sub(r"function allDisksW\(\) \{(\s*)var s = 0;",
    r"function allDisksW() {\1  if (state.wsDisksW !== null) return state.wsDisksW;\1  var s = 0;",
    "allDisksW-override", count=1)
sub(r"vals\.push\(d \? diskW\(d\) : 5\);",
    "vals.push(d ? (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(d)) : 5);",
    "spark-disks", count=1)
sub(r"rows\.push\(\{ name: dk\.title \+ ' · ' \+ dk\.name, src: dk\.type \+ ' \(' \+ dk\.load \+ '%\)', w: diskW\(dk\) \}\);",
    "rows.push({ name: dk.title + ' · ' + dk.name, src: dk.type + ' (' + dk.load + '%)', w: (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(dk)) });",
    "rows-disks", count=1)
sub(r"list\.push\(\[HW\.disks\[d\]\.title \+ ' — ' \+ HW\.disks\[d\]\.name, HW\.disks\[d\]\.type \+ ' \(' \+ HW\.disks\[d\]\.load \+ '%\)', diskW\(HW\.disks\[d\]\)\]\);",
    "list.push([HW.disks[d].title + ' — ' + HW.disks[d].name, HW.disks[d].type + ' (' + HW.disks[d].load + '%)', (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(HW.disks[d]))]);",
    "table-disks", count=1)

# ---------- 11. Кнопка истории: запрос к службе ----------
sub(r"\$\('btnGenHistory'\)\.addEventListener\('click', function\(\) \{.*?\}\);",
    "$('btnGenHistory').addEventListener('click', function() {\n  if (state.wsConnected) { requestHistory(); } else { state.hist = genHistory(); saveHistory(); }\n  renderHistory();\n  renderSidebar();\n});",
    "history-button", count=1, flags=re.DOTALL)
lit("Пересоздать историю", "Запросить историю из службы", "history-button-label")

# ---------- 12. Сохранение настроек -> set_config ----------
sub(r"settings\.wsUrl = \$\('setWs'\)\.value;",
    "settings.wsUrl = $('setWs').value;\n    pushSettingsToService();",
    "settings-push", count=1)

# ---------- Проверка ----------
print("исходная длина:", orig_len, "новая длина:", len(s))
zero = []
for name, n in counters:
    print(f"{name}={n}")
    if n == 0:
        zero.append(name)
if zero:
    print("НЕ ПРИМЕНЕНО:", ", ".join(zero))
    sys.exit(1)

with open(PATH, "w", encoding="utf-8") as f:
    f.write(s)
print("ЗАПИСАНО")
