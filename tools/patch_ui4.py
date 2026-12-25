import io, sys

P = r"X:\Strata\Workspace\wattledger\ui\index.html"
s = io.open(P, encoding="utf-8").read()
orig_len = len(s)

def rep(old, new, count=1):
    global s
    n = s.count(old)
    if n != count:
        print(f"FAIL: {old[:60]!r} count={n} expected={count}")
        sys.exit(1)
    s = s.replace(old, new)

# 1. CSS: встроенный виджет скрыт вне widget-режима
rep("body.widget-mode { background:transparent !important; overflow:hidden; }",
    "body.widget-mode { background:transparent !important; overflow:hidden; }\n  body:not(.widget-mode) .desktop-widget { display:none !important; }", 1)

# 2. normEff + acSystemW
rep("  function acSystemW() { return totalDcW() / settings.psuEff; }",
    "  function normEff(v){ v = Number(v); if(!isFinite(v) || v<=0) return 0.90; return v > 1 ? v/100 : v; }\n  function acSystemW() { return totalDcW() / normEff(settings.psuEff); }", 1)

# 3. replace_all: деления и отображение КПД
n1 = s.count("/settings.psuEff"); s = s.replace("/settings.psuEff", "/normEff(settings.psuEff)")
n2 = s.count("settings.psuEff*100"); s = s.replace("settings.psuEff*100", "normEff(settings.psuEff)*100")
print("div sites:", n1, "kpd sites:", n2)

# 4. WS: psu_eff — доля
rep("if (typeof d.psu_eff === 'number') settings.psuEff = d.psu_eff;",
    "if (typeof d.psu_eff === 'number') settings.psuEff = normEff(d.psu_eff);", 1)

# 5. WS: полное перезаписывание GPU (включая 0/null)
rep("""          var g = Array.isArray(d.gpu) ? d.gpu[0] : d.gpu;
          if (g) {
            if (typeof g.board_w === 'number') HW.gpu.watts = Math.round(g.board_w);
            if (typeof g.temp_c === 'number') HW.gpu.temp = g.temp_c;
            if (typeof g.load_pct === 'number') HW.gpu.load = Math.round(g.load_pct);
            if (g.source) HW.gpu.source = g.source;
          }""",
"""          var g = Array.isArray(d.gpu) ? d.gpu[0] : d.gpu;
          if (g) {
            HW.gpu.watts = typeof g.board_w === 'number' ? g.board_w : 0;
            HW.gpu.load = typeof g.load_pct === 'number' ? g.load_pct : 0;
            HW.gpu.temp = typeof g.temp_c === 'number' ? g.temp_c : null;
            HW.gpu.coreFreq = typeof g.core_mhz === 'number' ? g.core_mhz : 0;
            HW.gpu.memFreq = typeof g.mem_mhz === 'number' ? g.mem_mhz : 0;
            HW.gpu.volt = typeof g.volt_v === 'number' ? g.volt_v : 0;
            HW.gpu.fan = typeof g.fan_rpm === 'number' ? g.fan_rpm : 0;
            HW.gpu.source = (g.source === 'adl2') ? 'AMD ADL - плата'
              : (g.source === 'estimate') ? 'оценка (сенсор недоступен)'
              : (g.source || HW.gpu.source);
          }""", 1)

# 6. GPU DOM обновляется каждый тик (в updateLiveNumbers; resize-якорь не трогаем)
rep("      drawEnergyMainChart();\n    }\n    if (state.view === 'gpu') drawGpuCharts();",
    "      drawEnergyMainChart();\n    }\n    if (state.view === 'gpu') { renderGpu(); drawGpuCharts(); }", 1)

# 7. Sidebar: temp null
rep("    if ($('sb-gpu')) $('sb-gpu').textContent = HW.gpu.load+'% '+HW.gpu.temp+' °C · '+HW.gpu.watts+' W';",
    "    if ($('sb-gpu')) $('sb-gpu').textContent = HW.gpu.load+'% '+(HW.gpu.temp==null?'—':HW.gpu.temp)+' °C · '+HW.gpu.watts+' W';", 1)

# 8. Кнопки виджета → postMessage('show_widget')
rep("""      $('btnToggleWidget').addEventListener('click', function() {
        $('desktopWidget').classList.toggle('hidden');
        this.classList.toggle('active', !$('desktopWidget').classList.contains('hidden'));
      });
      $('btnWidgetTop').addEventListener('click', function() { $('btnToggleWidget').click(); });""",
"""      $('btnToggleWidget').addEventListener('click', function() {
        if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage('show_widget');
      });
      $('btnWidgetTop').addEventListener('click', function() {
        if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage('show_widget');
      });""", 1)

io.open(P, "w", encoding="utf-8").write(s)
print("OK", orig_len, "->", len(s))
