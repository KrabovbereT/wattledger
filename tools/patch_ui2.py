# -*- coding: utf-8 -*-
# Точечные правки ui/index.html: п.1 (виджет), п.4 (мёртвые кнопки), п.5 (энергоучёт), п.6 (temp/диски)
import io, sys

path = r"X:\Strata\Workspace\wattledger\ui\index.html"
s = io.open(path, encoding="utf-8").read()

def rep(old, new, n=1):
    global s
    c = s.count(old)
    if c != n:
        print("MISMATCH: expected %d, found %d for anchor: %r" % (n, c, old[:70]))
        sys.exit(1)
    s = s.replace(old, new)
    print("ok:", old[:60].replace("\n", "\\n"))

# 1. CSS карточки энергоучёта
rep("</style>",
""".energy-hero { margin:14px 0 4px; padding:14px 16px; background:linear-gradient(135deg,#1d1d24,#221d17); border:1px solid #3a3327; border-radius:10px; }
.energy-hero .eh-big { font-size:26px; color:var(--text); }
.energy-hero .eh-big b { color:#fbbf24; }
.energy-hero .eh-sub { margin-top:6px; color:var(--muted); font-size:13px; }
</style>""")

# 2. loadHistory: без демо-генерации
rep("    var h = genHistory();\n    storage.set('argus_power_hist_v4', JSON.stringify(h));\n    return h;",
    "    return { days: [], months: [], years: [] };")

# 3. fmt + buildEnergyTbody перед renderEnergy
rep("  function renderEnergy() {",
"""  function fmt(v, d) { return v === null ? '—' : v.toFixed(d); }
  function buildEnergyTbody(dc, ac, rate) {
    var rows = [
      { name:'CPU · ' + HW.cpu.name, src:'RAPL / AMD SMU', w: HW.cpu.watts },
      { name:'GPU 0 · ' + HW.gpu.name, src:'AMD ADL - плата', w: HW.gpu.watts },
      { name:'Память · ' + HW.ram.name, src:'модель DDR4', w: HW.ram.watts }
    ];
    for (var d = 0; d < HW.disks.length; d++) {
      var dk = HW.disks[d];
      rows.push({ name: dk.title + ' · ' + dk.name, src: dk.type + ' (' + dk.load + '%)', w: (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(dk)) });
    }
    rows.push({ name:'Ethernet · ' + HW.eth.name, src:'сеть', w: HW.eth.watts });
    rows.push({ name:'Плата / VRM / вентиляторы', src:'модель', w: settings.boardWatts });
    var tbody = '';
    for (var r = 0; r < rows.length; r++) {
      var row = rows[r];
      var acRow = row.w / settings.psuEff;
      tbody += '<tr><td>' + row.name + '</td><td style="color:var(--muted)">' + row.src + '</td>' +
        '<td class="num">' + row.w.toFixed(1) + '</td><td class="num">' + acRow.toFixed(1) + '</td>' +
        '<td class="num green">' + (acRow/1000*rate).toFixed(2) + '</td>' +
        '<td class="num">' + (row.w/dc*100).toFixed(1) + '%</td></tr>';
    }
    tbody += '<tr><td><b>Итого системный блок (DC)</b></td><td style="color:var(--muted)">датчики + модель</td>' +
      '<td class="num"><b>' + dc.toFixed(1) + '</b></td><td class="num"><b>' + (dc/settings.psuEff).toFixed(1) + '</b></td>' +
      '<td class="num green"><b>' + (dc/settings.psuEff/1000*rate).toFixed(2) + '</b></td><td class="num">100%</td></tr>' +
      '<tr><td><b>Монитор и периферия (AC)</b></td><td style="color:var(--muted)">вне датчиков WattLedger</td>' +
      '<td class="num">—</td><td class="num"><b>' + settings.extWatts.toFixed(1) + '</b></td>' +
      '<td class="num green"><b>' + (settings.extWatts/1000*rate).toFixed(2) + '</b></td><td class="num">—</td></tr>' +
      '<tr><td><b>Всего из розетки (AC)</b></td><td style="color:var(--muted)">DC / КПД + периферия</td>' +
      '<td class="num">—</td><td class="num amber"><b>' + ac.toFixed(1) + '</b></td>' +
      '<td class="num green"><b>' + (ac/1000*rate).toFixed(2) + '</b></td><td class="num">—</td></tr>';
    return tbody;
  }
  function renderEnergy() {""")

# 4. prevDay/prevMonth без демо-фолбэков (renderEnergy + renderHistory)
rep("    var prevDay = h.days[h.days.length - 2] ? h.days[h.days.length - 2].kwh : 8.6;\n    var prevMonth = h.months[h.months.length - 2] ? h.months[h.months.length - 2].kwh : 260;",
    "    var prevDay = h.days.length >= 2 ? h.days[h.days.length - 2].kwh : null;\n    var prevMonth = h.months.length >= 2 ? h.months[h.months.length - 2].kwh : null;", 3)

# 4b. updateWidget: без демо-фолбэков
rep("      $('wPrevDayKwh').textContent = prevDay.toFixed(2);\n      $('wPrevDayRub').textContent = (prevDay * rate).toFixed(2);\n      $('wMonthKwh').textContent = prevMonth.toFixed(1);\n      $('wMonthRub').textContent = (prevMonth * rate).toFixed(1);",
    "      $('wPrevDayKwh').textContent = fmt(prevDay,2);\n      $('wPrevDayRub').textContent = (prevDay === null ? '—' : (prevDay * rate).toFixed(2));\n      $('wMonthKwh').textContent = fmt(prevMonth,1);\n      $('wMonthRub').textContent = (prevMonth === null ? '—' : (prevMonth * rate).toFixed(1));")

# 5. stat-cell предыд. день/месяц в Энергоучёте
rep("        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий день</div><div class=\"s-val\">' + prevDay.toFixed(2) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevDay*rate).toFixed(2) + ' ₽</div></div>' +\n        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий месяц</div><div class=\"s-val\">' + prevMonth.toFixed(1) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevMonth*rate).toFixed(1) + ' ₽</div></div>' +",
    "        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий день</div><div class=\"s-val\">' + fmt(prevDay,2) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevDay === null ? '—' : (prevDay*rate).toFixed(2)) + ' ₽</div></div>' +\n        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий месяц</div><div class=\"s-val\">' + fmt(prevMonth,1) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevMonth === null ? '—' : (prevMonth*rate).toFixed(1)) + ' ₽</div></div>' +")

# 6. stat-cell в Истории
rep("        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий день</div><div class=\"s-val cyan\">' + prevDay.toFixed(2) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevDay*rate).toFixed(2) + ' ₽</div></div>' +\n        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий месяц</div><div class=\"s-val cyan\">' + prevMonth.toFixed(1) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevMonth*rate).toFixed(1) + ' ₽</div></div>' +",
    "        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий день</div><div class=\"s-val cyan\">' + fmt(prevDay,2) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevDay === null ? '—' : (prevDay*rate).toFixed(2)) + ' ₽</div></div>' +\n        '<div class=\"stat-cell\"><div class=\"s-label\">Предыдущий месяц</div><div class=\"s-val cyan\">' + fmt(prevMonth,1) + ' кВт·ч</div><div class=\"s-sub green\">' + (prevMonth === null ? '—' : (prevMonth*rate).toFixed(1)) + ' ₽</div></div>' +")

# 7. rows+tbody -> buildEnergyTbody
old7 = ("    var rows = [\n"
"      { name:'CPU · ' + HW.cpu.name, src:'RAPL / AMD SMU', w: HW.cpu.watts },\n"
"      { name:'GPU 0 · ' + HW.gpu.name, src:'AMD ADL - плата', w: HW.gpu.watts },\n"
"      { name:'Память · ' + HW.ram.name, src:'модель DDR4', w: HW.ram.watts }\n"
"    ];\n"
"    for (var d = 0; d < HW.disks.length; d++) {\n"
"      var dk = HW.disks[d];\n"
"      rows.push({ name: dk.title + ' · ' + dk.name, src: dk.type + ' (' + dk.load + '%)', w: (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(dk)) });\n"
"    }\n"
"    rows.push({ name:'Ethernet · ' + HW.eth.name, src:'сеть', w: HW.eth.watts });\n"
"    rows.push({ name:'Плата / VRM / вентиляторы', src:'модель', w: settings.boardWatts });\n"
"\n"
"    var tbody = '';\n"
"    for (var r = 0; r < rows.length; r++) {\n"
"      var row = rows[r];\n"
"      var acRow = row.w / settings.psuEff;\n"
"      tbody += '<tr><td>' + row.name + '</td><td style=\"color:var(--muted)\">' + row.src + '</td>' +\n"
"        '<td class=\"num\">' + row.w.toFixed(1) + '</td><td class=\"num\">' + acRow.toFixed(1) + '</td>' +\n"
"        '<td class=\"num green\">' + (acRow/1000*rate).toFixed(2) + '</td>' +\n"
"        '<td class=\"num\">' + (row.w/dc*100).toFixed(1) + '%</td></tr>';\n"
"    }\n"
"    tbody += '<tr><td><b>Итого системный блок (DC)</b></td><td style=\"color:var(--muted)\">датчики + модель</td>' +\n"
"      '<td class=\"num\"><b>' + dc.toFixed(1) + '</b></td><td class=\"num\"><b>' + (dc/settings.psuEff).toFixed(1) + '</b></td>' +\n"
"      '<td class=\"num green\"><b>' + (dc/settings.psuEff/1000*rate).toFixed(2) + '</b></td><td class=\"num\">100%</td></tr>' +\n"
"      '<tr><td><b>Монитор и периферия (AC)</b></td><td style=\"color:var(--muted)\">вне датчиков WattLedger</td>' +\n"
"      '<td class=\"num\">—</td><td class=\"num\"><b>' + settings.extWatts.toFixed(1) + '</b></td>' +\n"
"      '<td class=\"num green\"><b>' + (settings.extWatts/1000*rate).toFixed(2) + '</b></td><td class=\"num\">—</td></tr>' +\n"
"      '<tr><td><b>Всего из розетки (AC)</b></td><td style=\"color:var(--muted)\">DC / КПД + периферия</td>' +\n"
"      '<td class=\"num\">—</td><td class=\"num amber\"><b>' + ac.toFixed(1) + '</b></td>' +\n"
"      '<td class=\"num green\"><b>' + (ac/1000*rate).toFixed(2) + '</b></td><td class=\"num\">—</td></tr>';")
rep(old7, "    var tbody = buildEnergyTbody(dc, ac, rate);")

# 8. Крупная карточка «Сейчас из розетки»
rep("        '<div class=\"device-name\">Полный баланс DC → AC из розетки</div>' +\n      '</div>' +",
    "        '<div class=\"device-name\">Полный баланс DC → AC из розетки</div>' +\n      '</div>' +\n"
    "      '<div class=\"energy-hero\">' +\n"
    "        '<div class=\"eh-big\">Сейчас из розетки: <b id=\"ehAc\">' + ac.toFixed(0) + '</b> Вт (AC) = <b id=\"ehRub\" class=\"green\">' + (ac/1000*rate).toFixed(2) + '</b> ₽/час</div>' +\n"
    "        '<div class=\"eh-sub\">Системный блок: <b id=\"ehDcAc\">' + (dc/settings.psuEff).toFixed(1) + '</b> Вт (DC→AC) · Монитор и периферия: <b id=\"ehExt\">' + settings.extWatts.toFixed(0) + '</b> Вт</div>' +\n"
    "      '</div>' +")

# 9. id tbody для построчного обновления
rep("<tbody>' + tbody + '</tbody></table>'", "<tbody id=\"enTbody\">' + tbody + '</tbody></table>'")

# 10. Обновление карточки и таблицы каждую секунду
rep("      if ($('enTodayRub')) $('enTodayRub').textContent = (state.todayKwh * rate).toFixed(2) + ' ₽';",
    "      if ($('enTodayRub')) $('enTodayRub').textContent = (state.todayKwh * rate).toFixed(2) + ' ₽';\n"
    "      if ($('ehAc')) $('ehAc').textContent = ac.toFixed(0);\n"
    "      if ($('ehRub')) $('ehRub').textContent = (ac/1000*rate).toFixed(2);\n"
    "      if ($('ehDcAc')) $('ehDcAc').textContent = (dc/settings.psuEff).toFixed(1);\n"
    "      if ($('ehExt')) $('ehExt').textContent = settings.extWatts.toFixed(0);\n"
    "      if ($('enTbody')) $('enTbody').innerHTML = buildEnergyTbody(dc, ac, rate);")

# 11. temp_c == 0 -> null («— °C»)
rep("    HW.cpu.temp = (d.cpu.temp_c === null || d.cpu.temp_c === undefined) ? null : Math.round(d.cpu.temp_c);",
    "    HW.cpu.temp = (d.cpu.temp_c === null || d.cpu.temp_c === undefined || d.cpu.temp_c === 0) ? null : Math.round(d.cpu.temp_c);")
rep("    HW.gpu.temp = (g.temp_c === null || g.temp_c === undefined) ? null : Math.round(g.temp_c);",
    "    HW.gpu.temp = (g.temp_c === null || g.temp_c === undefined || g.temp_c === 0) ? null : Math.round(g.temp_c);")

# 12. Мёртвая sub-вкладка «Сведения» (CPU/GPU)
rep("          '<div class=\"sub-tabs\"><div class=\"sub-tab active\">Обзор</div><div class=\"sub-tab\">Сведения</div></div>' +",
    "          '<div class=\"sub-tabs\"><div class=\"sub-tab active\">Обзор</div></div>' +", 2)

# 13. Мёртвая segmented «Сетка/Фокус/Список»
rep("        '<div class=\"segmented\"><button class=\"active\">Сетка</button><button>Фокус</button><button>Список</button></div>' +\n", "")

# 14. Кнопки «Виджет» -> запрос отдельного окна приложению
rep("    $('btnToggleWidget').addEventListener('click', function() { $('widgetPopup').classList.toggle('show'); });\n    $('btnWidgetTop').addEventListener('click', function() { $('widgetPopup').classList.toggle('show'); });",
    "    function requestWidget() { if (window.chrome && window.chrome.webview) { window.chrome.webview.postMessage('show_widget'); } }\n"
    "    $('btnToggleWidget').addEventListener('click', requestWidget);\n"
    "    $('btnWidgetTop').addEventListener('click', requestWidget);")

# 15. Встраиваемый виджет убирается из главного окна
rep("    var wp = document.getElementById('widgetPopup');\n    if (wp) wp.classList.add('show');\n    var st = document.getElementById('widgetStatus');\n    if (st) st.textContent = 'WattLedger · виджет';\n  }",
    "    var wp = document.getElementById('widgetPopup');\n    if (wp) wp.classList.add('show');\n    var st = document.getElementById('widgetStatus');\n    if (st) st.textContent = 'WattLedger · виджет';\n  } else {\n    var wp2 = document.getElementById('widgetPopup');\n    if (wp2 && wp2.parentNode) wp2.parentNode.removeChild(wp2);\n    var bt = document.getElementById('btnWidgetTop');\n    if (bt) bt.style.display = 'none';\n  }")

# 16. Кнопка истории: только запрос к службе
rep("  if (state.wsConnected) { requestHistory(); } else { state.hist = genHistory(); saveHistory(); }",
    "  if (state.wsConnected) { requestHistory(); }")

io.open(path, "w", encoding="utf-8").write(s)
print("ALL DONE, new size:", len(s))
