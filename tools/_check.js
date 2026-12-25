
(function() {
  'use strict';

  function showError(msg) {
    var b = document.getElementById('errBanner');
    if (b) { b.style.display = 'block'; b.textContent = 'Ошибка запуска: ' + msg; }
  }
  window.addEventListener('error', function(e) {
    showError((e.message || 'unknown') + ' @ строка ' + (e.lineno || '?'));
  });

  // Безопасное хранилище (не падает при запрете localStorage)
  var memStore = {};
  var storage = {
    get: function(k) {
      try { return localStorage.getItem(k); } catch(e) { return memStore[k] || null; }
    },
    set: function(k, v) {
      try { localStorage.setItem(k, v); } catch(e) { memStore[k] = v; }
    },
    remove: function(k) {
      try { localStorage.removeItem(k); } catch(e) { delete memStore[k]; }
    }
  };

  var $ = function(id) { return document.getElementById(id); };

  // ===== Профиль оборудования со скриншотов WattLedger =====
  var HW = {
    cpu: {
      id: 'cpu', title: 'CPU', name: 'AMD Ryzen 7 5800X',
      load: 61, freq: 4.43, temp: 65, watts: 95, baseFreq: 3.40,
      sockets: 1, cores: 8, threads: 16, l1: '512 KB', l2: '4,0 MB', l3: '32,0 MB',
      processes: 188, handles: 3186, descriptors: 108870, uptime: '05:16:18',
      source: 'RAPL / AMD SMU (PawnIO)'
    },
    ram: { id: 'ram', title: 'Память', name: '32 GB DDR4', used: '30,4 / 31,9 GB (95%)', watts: 9.0 },
    gpu: {
      id: 'gpu', title: 'GPU 0', name: 'AMD Radeon RX 7800 XT',
      load: 91, coreFreq: 2638, memFreq: 2425, volt: 1.083, temp: 52, fan: 805,
      watts: 128, vramDedicated: '15,1 / 15,8 GB', vramShared: '1,1 / 16,0 GB',
      engine3d: 14, engineCopy: 3, engineCompute: 91,
      driver: '32.0.32031.5009', driverDate: '2026-12-13', dx: '12 (FL 12.2)',
      maxTemp: '110 °C', engines: 7, maxCoreFreq: '2 254 MHz',
      source: 'AMD ADL - плата'
    },
    disks: [
      { id:'d0', title:'Диск 0 (D:)', name:'WDC WD10EZEX-08W...', type:'HDD (SATA)', load:0, temp:null, idle:5.5, active:9.0 },
      { id:'d1', title:'Диск 1 (E:)', name:'120GB SSD', type:'SSD (SATA)', load:0, temp:null, idle:0.8, active:2.5 },
      { id:'d2', title:'Диск 2 (F:)', name:'WDC WD1600BEVT-22...', type:'HDD (SATA)', load:0, temp:null, idle:4.5, active:8.0 },
      { id:'d3', title:'Диск 3 (G:)', name:'WDC WD10EZEX-08W...', type:'HDD (SATA)', load:0, temp:null, idle:5.5, active:9.0 },
      { id:'d4', title:'Диск 4 (C:)', name:'WD_BLACK SN770 250...', type:'SSD (NVMe)', load:7, temp:49, idle:2.2, active:6.5 },
      { id:'d5', title:'Диск 5 (X:)', name:'ARDOR GAMING m.2...', type:'SSD (NVMe)', load:30, temp:47, idle:2.5, active:7.0 }
    ],
    eth: { id:'eth', title:'Ethernet', name:'Intel I211 Gigabit', watts: 1.5 }
  };

  var settings = {
    tariff: 5.00,
    tariffPeak: 6.50,
    tariffNight: 3.20,
    useZones: false,
    psuEff: 0.90,
    boardWatts: 35.0,
    extWatts: 45.0,
    wsUrl: 'ws://127.0.0.1:8765'
  };

  // ===== История =====
  function genHistory() {
    var now = new Date();
    var days = [], months = [];
    for (var i = 31; i >= 0; i--) {
      var d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
      var wk = (d.getDay() === 0 || d.getDay() === 6);
      var kwh = (wk ? 11.2 : 8.4) + (Math.random() * 2.2 - 1.1);
      days.push({ date: d.getFullYear() + '-' + pad2(d.getMonth()+1) + '-' + pad2(d.getDate()), kwh: +kwh.toFixed(2) });
    }
    for (var m = 11; m >= 0; m--) {
      var dm = new Date(now.getFullYear(), now.getMonth() - m, 1);
      months.push({ key: dm.getFullYear() + '-' + pad2(dm.getMonth()+1), kwh: +(245 + Math.random() * 70).toFixed(1) });
    }
    return { days: days, months: months };
  }
  function pad2(n) { return n < 10 ? '0' + n : '' + n; }
  function loadHistory() {
    try {
      var raw = storage.get('wattledger_hist_v1');
      if (raw) {
        var parsed = JSON.parse(raw);
        if (parsed && parsed.days && parsed.months) return parsed;
      }
    } catch(e) {}
    return { days: [], months: [], years: [] };
  }
  function saveHistory() {
    try { storage.set('argus_power_hist_v4', JSON.stringify(state.hist)); } catch(e) {}
  }

  var state = {
    view: 'gpu',
    subTab: 'overview',
    layoutMode: 'grid',
    selected: 'gpu',
    historyTab: 'day',
    live: [],
    todayKwh: 0,
    sessionSec: 0,
    lastTick: performance.now(),
    ws: null,
    wsConnected: false,
wsDisksW: null,
    hist: loadHistory()
  };

  // ===== Тариф и мощность =====
  function currentRate(date) {
    date = date || new Date();
    if (!settings.useZones) return settings.tariff;
    var h = date.getHours();
    if ((h >= 7 && h < 10) || (h >= 17 && h < 21)) return settings.tariffPeak;
    if (h >= 23 || h < 7) return settings.tariffNight;
    return settings.tariff;
  }
  function diskW(d) { return d.idle + (d.active - d.idle) * (d.load / 100); }
  function allDisksW() {
      if (state.wsDisksW !== null) return state.wsDisksW;
      var s = 0;
    for (var i = 0; i < HW.disks.length; i++) s += diskW(HW.disks[i]);
    return s;
  }
  function totalDcW() {
    return HW.cpu.watts + HW.gpu.watts + HW.ram.watts + allDisksW() + HW.eth.watts + settings.boardWatts;
  }
  function totalAcW() {
    return totalDcW() / settings.psuEff + settings.extWatts;
  }

  // ===== Отрисовка левой панели =====
  function renderSidebar() {
    var el = $('sidebar');
    if (!el) return;
    var items = [
      { id:'cpu', title:'CPU', sub:HW.cpu.name, sub2:HW.cpu.load + '% ' + HW.cpu.freq.toFixed(2).replace('.',',') + ' GHz · ' + HW.cpu.watts + ' W' },
      { id:'ram', title:'Память', sub:HW.ram.name, sub2:HW.ram.used },
      { id:'d0', title:HW.disks[0].title, sub:HW.disks[0].name, sub2:HW.disks[0].type + ' ' + HW.disks[0].load + '%' },
      { id:'d1', title:HW.disks[1].title, sub:HW.disks[1].name, sub2:HW.disks[1].type + ' ' + HW.disks[1].load + '%' },
      { id:'d2', title:HW.disks[2].title, sub:HW.disks[2].name, sub2:HW.disks[2].type + ' ' + HW.disks[2].load + '%' },
      { id:'d3', title:HW.disks[3].title, sub:HW.disks[3].name, sub2:HW.disks[3].type + ' ' + HW.disks[3].load + '%' },
      { id:'d4', title:HW.disks[4].title, sub:HW.disks[4].name, sub2:HW.disks[4].type + ' ' + HW.disks[4].load + '% ' + (HW.disks[4].temp ? HW.disks[4].temp + ' °C' : '') },
      { id:'d5', title:HW.disks[5].title, sub:HW.disks[5].name, sub2:HW.disks[5].type + ' ' + HW.disks[5].load + '% ' + (HW.disks[5].temp ? HW.disks[5].temp + ' °C' : '') },
      { id:'eth', title:'Ethernet', sub:HW.eth.name, sub2:'1,2 KB/s · 1,1 KB/s' },
      { id:'gpu', title:'GPU 0', sub:'AMD Radeon RX 7800 XT', sub2:HW.gpu.load + '% ' + (HW.gpu.temp === null ? '— °C' : HW.gpu.temp + ' °C · ' + HW.gpu.watts + ' W') },
      { id:'energy', title:'Энергоучёт', sub:'AC из розетки · ₽', sub2: totalAcW().toFixed(0) + ' Вт · ' + (totalAcW()/1000*currentRate()).toFixed(2) + ' ₽/ч', ac:true }
    ];

    var html = '';
    for (var i = 0; i < items.length; i++) {
      var it = items[i];
      html += '<div class="comp-item ' + (it.id === state.selected ? 'active' : '') + '" data-comp="' + it.id + '">' +
        '<div class="comp-info">' +
          '<div class="comp-title">' + it.title + (it.ac ? '<span class="ac-badge">AC</span>' : '') + '</div>' +
          '<div class="comp-sub">' + it.sub + '</div>' +
          '<div class="comp-sub2">' + it.sub2 + '</div>' +
        '</div>' +
        '<canvas class="mini-canvas" width="82" height="42" data-spark="' + it.id + '"></canvas>' +
      '</div>';
    }
    el.innerHTML = html;

    var nodes = el.querySelectorAll('.comp-item');
    for (var j = 0; j < nodes.length; j++) {
      nodes[j].addEventListener('click', function() {
        var id = this.getAttribute('data-comp');
        state.selected = id;
        if (id === 'cpu' || id === 'gpu') state.view = id;
        else if (id === 'energy') state.view = 'energy';
        else state.view = 'components';
        renderSidebar();
        renderMain();
        syncToolbar();
      });
    }
    drawMiniSparks();
  }

  function drawMiniSparks() {
    var canvases = document.querySelectorAll('canvas[data-spark]');
    for (var i = 0; i < canvases.length; i++) {
      var c = canvases[i];
      var id = c.getAttribute('data-spark');
      var ctx = c.getContext('2d');
      var W = c.width, H = c.height;
      ctx.clearRect(0, 0, W, H);
      var color = id === 'cpu' ? '#38bdf8' : id === 'gpu' ? '#f43f5e' : id === 'ram' ? '#818cf8' : id === 'eth' ? '#4ade80' : id === 'energy' ? '#fbbf24' : '#f59e0b';
      var vals = [];
      var hist = state.live;
      for (var k = Math.max(0, hist.length - 24); k < hist.length; k++) {
        var p = hist[k];
        if (id === 'cpu') vals.push(p.cpuW);
        else if (id === 'gpu') vals.push(p.gpuW);
        else if (id === 'energy') vals.push(p.acW);
        else if (id === 'ram') vals.push(HW.ram.watts + Math.sin(p.t / 400) * 0.8);
        else if (id === 'eth') vals.push(1.5 + Math.random() * 0.4);
        else {
          var d = null;
          for (var dIdx = 0; dIdx < HW.disks.length; dIdx++) if (HW.disks[dIdx].id === id) d = HW.disks[dIdx];
          vals.push(d ? (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(d)) : 5);
        }
      }
      if (vals.length < 2) continue;
      var maxV = Math.max.apply(null, vals.concat([10])) * 1.15;
      var minV = 0;
      ctx.beginPath();
      for (var vIdx = 0; vIdx < vals.length; vIdx++) {
        var x = (vIdx / (vals.length - 1)) * W;
        var y = H - ((vals[vIdx] - minV) / (maxV - minV || 1)) * (H - 6) - 3;
        if (vIdx === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      }
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.6;
      ctx.stroke();
      ctx.lineTo(W, H); ctx.lineTo(0, H); ctx.closePath();
      var g = ctx.createLinearGradient(0, 0, 0, H);
      g.addColorStop(0, color + '55');
      g.addColorStop(1, color + '05');
      ctx.fillStyle = g;
      ctx.fill();
    }
  }

  // ===== График WattLedger-стиля =====
  function drawChart(canvasId, series, color, opts) {
    opts = opts || {};
    var c = $(canvasId);
    if (!c) return;
    var rect = c.getBoundingClientRect();
    var W = Math.max(80, Math.floor(rect.width || c.width || 200));
    var H = Math.max(40, Math.floor(rect.height || c.height || 90));
    c.width = W; c.height = H;
    var ctx = c.getContext('2d');
    ctx.clearRect(0, 0, W, H);

    ctx.strokeStyle = '#222228';
    ctx.lineWidth = 1;
    var cols = opts.cols || 8, rows = opts.rows || 3;
    for (var i = 1; i < cols; i++) {
      var x = (W / cols) * i;
      ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke();
    }
    for (var j = 1; j < rows; j++) {
      var y = (H / rows) * j;
      ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke();
    }
    if (!series || series.length < 2) return;

    var maxV = opts.maxV || Math.max.apply(null, series.concat([10])) * 1.12;
    var minV = opts.minV !== undefined ? opts.minV : 0;

    ctx.beginPath();
    for (var s = 0; s < series.length; s++) {
      var px = (s / (series.length - 1)) * W;
      var py = H - ((series[s] - minV) / (maxV - minV || 1)) * (H - 10) - 5;
      if (s === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
    }
    ctx.lineTo(W, H); ctx.lineTo(0, H); ctx.closePath();
    var grad = ctx.createLinearGradient(0, 0, 0, H);
    grad.addColorStop(0, color + '55');
    grad.addColorStop(1, color + '04');
    ctx.fillStyle = grad;
    ctx.fill();

    ctx.beginPath();
    for (var s2 = 0; s2 < series.length; s2++) {
      var px2 = (s2 / (series.length - 1)) * W;
      var py2 = H - ((series[s2] - minV) / (maxV - minV || 1)) * (H - 10) - 5;
      if (s2 === 0) ctx.moveTo(px2, py2); else ctx.lineTo(px2, py2);
    }
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.8;
    ctx.stroke();
  }

  // ===== Главные экраны =====
  function renderMain() {
    if (state.view === 'gpu') renderGpu();
    else if (state.view === 'cpu') renderCpu();
    else if (state.view === 'energy') renderEnergy();
    else if (state.view === 'history') renderHistory();
    else if (state.view === 'components') renderComponents();
    else if (state.view === 'settings') renderSettings();
    redrawCurrentCharts();
  }

  function renderGpu() {
    var g = HW.gpu;
    var rate = currentRate();
    var gpuAc = g.watts / settings.psuEff;
    var main = $('main');
    main.innerHTML =
      '<div class="main-header">' +
        '<div class="main-title-row"><div class="main-title">GPU 0</div>' +
          '<div class="sub-tabs"><div class="sub-tab active">Обзор</div></div>' +
        '</div>' +
        '<div class="device-name">' + g.name + '</div>' +
      '</div>' +
      '<div class="view-toolbar">' +
        '<select class="select-dark"><option>Умный</option><option>Точный</option></select>' +
      '</div>' +
      '<div class="section-label"><span>Использование механизма</span><span>100%</span></div>' +
      '<div class="chart-row-3">' +
        '<div class="chart-box"><div class="chart-head"><span>3D ⌄</span><b id="lbl3d">' + g.engine3d + '%</b></div><canvas class="chart-canvas" id="g3d"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Copy ⌄</span><b id="lblCopy">' + g.engineCopy + '%</b></div><canvas class="chart-canvas" id="gcopy"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Compute 0 ⌄</span><b id="lblComp">' + g.engineCompute + '%</b></div><canvas class="chart-canvas" id="gcomp"></canvas></div>' +
      '</div>' +
      '<div class="chart-row-2">' +
        '<div class="chart-box"><div class="chart-head"><span>Выделенная память GPU</span><b>15,8 GB</b></div><canvas class="chart-canvas tall" id="gvram1"></canvas><div class="chart-foot"><span>60 секунд</span><span>0</span></div></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Общая память GPU</span><b>16,0 GB</b></div><canvas class="chart-canvas tall" id="gvram2"></canvas><div class="chart-foot"><span>60 секунд</span><span>0</span></div></div>' +
      '</div>' +
      '<div class="stats-grid">' +
        '<div class="stat-cell"><div class="s-label">Загрузка</div><div class="s-val pink" id="gpuLoadVal">' + g.load + ' %</div><div class="s-sub">Механизмы процессов</div></div>' +
        '<div class="stat-cell"><div class="s-label">Выделенная память GPU</div><div class="s-val">' + g.vramDedicated + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Общая память GPU</div><div class="s-val">' + g.vramShared + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Температура GPU</div><div class="s-val" id="gpuTempVal">' + (g.temp === null ? '— °C' : g.temp + ' °C') + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Вентилятор</div><div class="s-val" id="gpuFanVal">' + g.fan + ' RPM</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота ядра</div><div class="s-val" id="gpuCoreFreqVal">' + g.coreFreq + ' MHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота памяти</div><div class="s-val">' + g.memFreq + ' MHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Напряжение ядра</div><div class="s-val">' + g.volt.toFixed(3).replace('.',',') + ' V</div></div>' +
        '<div class="stat-cell"><div class="s-label">Мощность</div><div class="s-val pink" id="gpuWattVal">' + g.watts + ' W</div><div class="s-sub" id="gpuAcVal">≈ ' + gpuAc.toFixed(0) + ' Вт AC</div></div>' +
        '<div class="stat-cell"><div class="s-label">Стоимость GPU</div><div class="s-val green" id="gpuRubVal">' + (gpuAc/1000*rate).toFixed(2) + ' ₽/ч</div><div class="s-sub">сегодня: <span id="gpuTodayVal">' + (state.todayKwh*1000).toFixed(0) + '</span> Вт·ч</div></div>' +
      '</div>' +
      '<div class="details-row">' +
        '<div>' +
          '<div class="detail-line"><span>Источник данных о мощности</span><b>' + g.source + '</b></div>' +
          '<div class="detail-line"><span>Версия драйвера</span><b>' + g.driver + '</b></div>' +
          '<div class="detail-line"><span>Дата драйвера</span><b>' + g.driverDate + '</b></div>' +
          '<div class="detail-line"><span>Версия DirectX</span><b>' + g.dx + '</b></div>' +
        '</div>' +
        '<div>' +
          '<div class="detail-line"><span>Максимальная температура</span><b>' + g.maxTemp + '</b></div>' +
          '<div class="detail-line"><span>Механизмы</span><b>' + g.engines + '</b></div>' +
          '<div class="detail-line"><span>Максимальная частота ядра</span><b>' + g.maxCoreFreq + '</b></div>' +
          '<div class="detail-line"><span>Тариф</span><b id="gpuTariffVal">' + rate.toFixed(2) + ' ₽/кВт·ч</b></div>' +
        '</div>' +
      '</div>';
  }

  function renderCpu() {
    var c = HW.cpu;
    var rate = currentRate();
    var cpuAc = c.watts / settings.psuEff;
    var coresHtml = '';
    for (var i = 0; i < 16; i++) {
      var load = Math.round(55 + Math.sin(i * 1.7) * 28);
      coresHtml += '<div class="chart-box"><div class="chart-head"><span>' + i + ' · 4,45 GHz</span><b>' + load + '%</b></div>' +
        '<canvas class="chart-canvas core" id="core' + i + '"></canvas></div>';
    }

    $('main').innerHTML =
      '<div class="main-header">' +
        '<div class="main-title-row"><div class="main-title">CPU</div>' +
          '<div class="sub-tabs"><div class="sub-tab active">Обзор</div></div>' +
        '</div>' +
        '<div class="device-name">' + c.name + '</div>' +
      '</div>' +
      '<div class="section-label"><span>Логические процессоры (16)</span><span>Использование</span></div>' +
      '<div class="chart-row-4">' + coresHtml + '</div>' +
      '<div class="stats-grid">' +
        '<div class="stat-cell"><div class="s-label">Загрузка</div><div class="s-val cyan" id="cpuLoadVal">' + c.load + ' %</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота</div><div class="s-val" id="cpuFreqVal">' + c.freq.toFixed(2).replace('.',',') + ' GHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Температура</div><div class="s-val" id="cpuTempVal">' + (c.temp === null ? '— °C' : c.temp + ' °C') + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Мощность</div><div class="s-val cyan" id="cpuWattVal">' + c.watts + ' W</div><div class="s-sub" id="cpuAcVal">≈ ' + cpuAc.toFixed(0) + ' Вт AC</div></div>' +
        '<div class="stat-cell"><div class="s-label">Стоимость CPU</div><div class="s-val green" id="cpuRubVal">' + (cpuAc/1000*rate).toFixed(2) + ' ₽/ч</div></div>' +
        '<div class="stat-cell"><div class="s-label">Процессы</div><div class="s-val">' + c.processes + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Потоки</div><div class="s-val">' + c.handles + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Дескрипторы</div><div class="s-val">' + c.descriptors + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Время работы</div><div class="s-val">' + c.uptime + '</div></div>' +
        '<div class="stat-cell"><div class="s-label">Базовая частота</div><div class="s-val">' + c.baseFreq.toFixed(2).replace('.',',') + ' GHz</div></div>' +
      '</div>' +
      '<div class="details-row">' +
        '<div>' +
          '<div class="detail-line"><span>Источник данных о мощности</span><b>' + c.source + '</b></div>' +
          '<div class="detail-line"><span>Сокеты / Ядра / Логические процессоры</span><b>' + c.sockets + ' / ' + c.cores + ' / ' + c.threads + '</b></div>' +
          '<div class="detail-line"><span>Виртуализация</span><b>Включено</b></div>' +
        '</div>' +
        '<div>' +
          '<div class="detail-line"><span>Кэш L1 / L2 / L3</span><b>' + c.l1 + ' / ' + c.l2 + ' / ' + c.l3 + '</b></div>' +
          '<div class="detail-line"><span>Сегодня накоплено</span><b>' + state.todayKwh.toFixed(3) + ' кВт·ч · ' + (state.todayKwh*rate).toFixed(2) + ' ₽</b></div>' +
        '</div>' +
      '</div>';
  }

  function fmt(v, d) { return v === null ? '—' : v.toFixed(d); }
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
  function renderEnergy() {
    var dc = totalDcW();
    var ac = totalAcW();
    var rate = currentRate();
    var h = state.hist;
    var prevDay = h.days.length >= 2 ? h.days[h.days.length - 2].kwh : null;
    var prevMonth = h.months.length >= 2 ? h.months[h.months.length - 2].kwh : null;
    var prevYear = 0;
    for (var i = 0; i < h.months.length; i++) prevYear += h.months[i].kwh;

    var tbody = buildEnergyTbody(dc, ac, rate);

    $('main').innerHTML =
      '<div class="main-header">' +
        '<div class="main-title-row"><div class="main-title">Энергоучёт</div><div class="sub-tabs"><div class="sub-tab active">Обзор</div></div></div>' +
        '<div class="device-name">Полный баланс DC → AC из розетки</div>' +
      '</div>' +
      '<div class="energy-hero">' +
        '<div class="eh-big">Сейчас из розетки: <b id="ehAc">' + ac.toFixed(0) + '</b> Вт (AC) = <b id="ehRub" class="green">' + (ac/1000*rate).toFixed(2) + '</b> ₽/час</div>' +
        '<div class="eh-sub">Системный блок: <b id="ehDcAc">' + (dc/settings.psuEff).toFixed(1) + '</b> Вт (DC→AC) · Монитор и периферия: <b id="ehExt">' + settings.extWatts.toFixed(0) + '</b> Вт</div>' +
      '</div>' +
      '<div class="chart-row-2">' +
        '<div class="chart-box"><div class="chart-head"><span>Мощность из розетки (AC)</span><b id="enAcLbl">' + ac.toFixed(1) + ' W</b></div><canvas class="chart-canvas tall" id="enAcChart"></canvas><div class="chart-foot"><span>60 секунд</span><span>0</span></div></div>' +
        '<div class="chart-box"><div class="chart-head"><span>DC-нагрузка компонентов</span><b id="enDcLbl">' + dc.toFixed(1) + ' W</b></div><canvas class="chart-canvas tall" id="enDcChart"></canvas><div class="chart-foot"><span>60 секунд</span><span>0</span></div></div>' +
      '</div>' +
      '<div class="stats-grid" style="grid-template-columns:repeat(4,1fr);">' +
        '<div class="stat-cell"><div class="s-label">Текущая мощность (AC)</div><div class="s-val amber" id="enNowAc">' + ac.toFixed(1) + ' W</div><div class="s-sub" id="enNowDc">DC: ' + dc.toFixed(1) + ' W · КПД ' + (settings.psuEff*100).toFixed(0) + '%</div></div>' +
        '<div class="stat-cell"><div class="s-label">Сегодня</div><div class="s-val cyan" id="enTodayKwh">' + state.todayKwh.toFixed(3) + ' кВт·ч</div><div class="s-sub green" id="enTodayRub">' + (state.todayKwh*rate).toFixed(2) + ' ₽</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий день</div><div class="s-val">' + fmt(prevDay,2) + ' кВт·ч</div><div class="s-sub green">' + (prevDay === null ? '—' : (prevDay*rate).toFixed(2)) + ' ₽</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий месяц</div><div class="s-val">' + fmt(prevMonth,1) + ' кВт·ч</div><div class="s-sub green">' + (prevMonth === null ? '—' : (prevMonth*rate).toFixed(1)) + ' ₽</div></div>' +
      '</div>' +
      '<div class="section-label" style="margin-top:16px;"><span>Разбивка по оборудованию</span><span>Доля</span></div>' +
      '<table class="argus-table"><thead><tr><th>Компонент</th><th>Источник</th><th class="num">DC, Вт</th><th class="num">AC, Вт</th><th class="num">₽/ч</th><th class="num">Доля</th></tr></thead><tbody id="enTbody">' + tbody + '</tbody></table>' +
      '<div class="details-row" style="margin-top:12px;"><div>' +
        '<div class="detail-line"><span>Предыдущий год</span><b>' + prevYear.toFixed(0) + ' кВт·ч · ' + (prevYear*rate).toFixed(0) + ' ₽</b></div>' +
        '<div class="detail-line"><span>Прогноз за год</span><b>' + (ac*24*365/1000).toFixed(0) + ' кВт·ч · ' + (ac*24*365/1000*rate).toFixed(0) + ' ₽</b></div>' +
      '</div><div>' +
        '<div class="detail-line"><span>Плата / VRM / вентиляторы</span><b>' + settings.boardWatts + ' Вт (DC)</b></div>' +
        '<div class="detail-line"><span>Монитор + периферия</span><b>' + settings.extWatts + ' Вт (AC)</b></div>' +
      '</div></div>';
  }

  function renderHistory() {
    var rate = currentRate();
    var h = state.hist;
    var prevDay = h.days.length >= 2 ? h.days[h.days.length - 2].kwh : null;
    var prevMonth = h.months.length >= 2 ? h.months[h.months.length - 2].kwh : null;
    var prevYear = 0;
    for (var i = 0; i < h.months.length; i++) prevYear += h.months[i].kwh;

    $('main').innerHTML =
      '<div class="main-header">' +
        '<div class="main-title-row"><div class="main-title">История потребления</div>' +
          '<div class="sub-tabs">' +
            '<div class="sub-tab ' + (state.historyTab === 'day' ? 'active' : '') + '" data-htab="day">Предыдущий день</div>' +
            '<div class="sub-tab ' + (state.historyTab === 'month' ? 'active' : '') + '" data-htab="month">Месяц</div>' +
            '<div class="sub-tab ' + (state.historyTab === 'year' ? 'active' : '') + '" data-htab="year">Год</div>' +
          '</div>' +
        '</div>' +
        '<div class="device-name">Тариф: ' + rate.toFixed(2) + ' ₽ / кВт·ч</div>' +
      '</div>' +
      '<div class="stats-grid" style="grid-template-columns:repeat(3,1fr);">' +
        '<div class="stat-cell"><div class="s-label">Предыдущий день</div><div class="s-val cyan">' + fmt(prevDay,2) + ' кВт·ч</div><div class="s-sub green">' + (prevDay === null ? '—' : (prevDay*rate).toFixed(2)) + ' ₽</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий месяц</div><div class="s-val cyan">' + fmt(prevMonth,1) + ' кВт·ч</div><div class="s-sub green">' + (prevMonth === null ? '—' : (prevMonth*rate).toFixed(1)) + ' ₽</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий год</div><div class="s-val cyan">' + prevYear.toFixed(0) + ' кВт·ч</div><div class="s-sub green">' + (prevYear*rate).toFixed(0) + ' ₽</div></div>' +
      '</div>' +
      '<div class="chart-box" style="margin-top:12px;"><div class="chart-head"><span id="histTitle">Потребление</span><b id="histTotal"></b></div>' +
        '<canvas class="chart-canvas" style="height:170px;" id="histCanvas"></canvas></div>' +
      '<div style="margin-top:10px; max-height:190px; overflow-y:auto;">' +
        '<table class="argus-table"><thead><tr><th>Период</th><th class="num">кВт·ч</th><th class="num">Стоимость, ₽</th></tr></thead><tbody id="histTbody"></tbody></table>' +
      '</div>';

    var tabs = document.querySelectorAll('[data-htab]');
    for (var t = 0; t < tabs.length; t++) {
      tabs[t].addEventListener('click', function() {
        state.historyTab = this.getAttribute('data-htab');
        renderHistory();
        drawHistoryChart();
      });
    }
    drawHistoryChart();
  }

  function drawHistoryChart() {
    var rate = currentRate();
    var h = state.hist;
    var labels = [], values = [], title = '';
    var prevDay = h.days[h.days.length - 2] ? h.days[h.days.length - 2].kwh : 8.6;
    var prevYear = 0;
    for (var i = 0; i < h.months.length; i++) prevYear += h.months[i].kwh;

    if (state.historyTab === 'day') {
      title = 'Предыдущий день (кВт·ч по часам)';
      for (var hr = 0; hr < 24; hr++) {
        labels.push(pad2(hr) + ':00');
        var f = (hr >= 18 && hr <= 23) ? 0.07 : (hr >= 9 && hr <= 17) ? 0.045 : 0.022;
        values.push(+(prevDay * f).toFixed(3));
      }
      if ($('histTotal')) $('histTotal').textContent = prevDay.toFixed(2) + ' кВт·ч · ' + (prevDay*rate).toFixed(2) + ' ₽';
    } else if (state.historyTab === 'month') {
      title = 'Последние 30 дней (кВт·ч)';
      var days = h.days.slice(-30);
      for (var d = 0; d < days.length; d++) { labels.push(days[d].date.slice(5)); values.push(days[d].kwh); }
      var sumM = 0; for (var s = 0; s < values.length; s++) sumM += values[s];
      if ($('histTotal')) $('histTotal').textContent = sumM.toFixed(1) + ' кВт·ч';
    } else {
      title = 'Год по месяцам (кВт·ч)';
      for (var m = 0; m < h.months.length; m++) { labels.push(h.months[m].key); values.push(h.months[m].kwh); }
      if ($('histTotal')) $('histTotal').textContent = prevYear.toFixed(0) + ' кВт·ч';
    }
    if ($('histTitle')) $('histTitle').textContent = title;

    var c = $('histCanvas');
    if (c) {
      var rect = c.getBoundingClientRect();
      var W = Math.max(200, Math.floor(rect.width || 600));
      var H = 170;
      c.width = W; c.height = H;
      var ctx = c.getContext('2d');
      ctx.clearRect(0, 0, W, H);
      ctx.strokeStyle = '#222228';
      for (var j = 1; j < 3; j++) { var y = (H/3)*j; ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke(); }
      var maxV = Math.max.apply(null, values.concat([1])) * 1.15;
      var bw = W / values.length;
      for (var k = 0; k < values.length; k++) {
        var bh = (values[k] / maxV) * (H - 26);
        var x = k * bw + bw * 0.15;
        var yy = H - bh - 10;
        var g = ctx.createLinearGradient(0, yy, 0, H);
        g.addColorStop(0, '#38bdf8'); g.addColorStop(1, 'rgba(56,189,248,0.12)');
        ctx.fillStyle = g;
        ctx.fillRect(x, yy, Math.max(2, bw * 0.7), bh);
      }
      ctx.fillStyle = '#71717a'; ctx.font = '10px Segoe UI';
      var step = Math.ceil(labels.length / 10);
      for (var l = 0; l < labels.length; l++) {
        if (l % step === 0 || l === labels.length - 1) ctx.fillText(labels[l], l * bw + 2, H - 2);
      }
    }

    var tb = $('histTbody');
    if (tb) {
      var rowsHtml = '';
      for (var r = labels.length - 1; r >= 0; r--) {
        rowsHtml += '<tr><td>' + labels[r] + '</td><td class="num">' + values[r].toFixed(2) + '</td><td class="num green">' + (values[r]*rate).toFixed(2) + ' ₽</td></tr>';
      }
      tb.innerHTML = rowsHtml;
    }
  }

  function renderComponents() {
    var rate = currentRate();
    var html = '<div class="main-header"><div class="main-title-row"><div class="main-title">Компоненты и датчики</div></div><div class="device-name">Профиль WattLedger v1.0</div></div>' +
      '<table class="argus-table"><thead><tr><th>Устройство</th><th>Интерфейс</th><th class="num">Мощность</th><th class="num">кВт·ч/сутки</th><th class="num">₽/сутки</th></tr></thead><tbody>';
    var list = [
      ['AMD Ryzen 7 5800X', 'RAPL / AMD SMU', HW.cpu.watts],
      ['AMD Radeon RX 7800 XT', 'AMD ADL - плата', HW.gpu.watts],
      ['32 GB DDR4', 'модель', HW.ram.watts]
    ];
    for (var d = 0; d < HW.disks.length; d++) list.push([HW.disks[d].title + ' — ' + HW.disks[d].name, HW.disks[d].type + ' (' + HW.disks[d].load + '%)', (state.wsDisksW !== null ? state.wsDisksW / HW.disks.length : diskW(HW.disks[d]))]);
    list.push(['Intel I211 Gigabit', 'Ethernet', HW.eth.watts]);
    list.push(['Плата / VRM / вентиляторы', 'модель', settings.boardWatts]);
    for (var i = 0; i < list.length; i++) {
      var kwh = list[i][2] * 24 / 1000;
      html += '<tr><td>' + list[i][0] + '</td><td style="color:var(--muted)">' + list[i][1] + '</td>' +
        '<td class="num">' + list[i][2].toFixed(1) + ' W</td><td class="num">' + kwh.toFixed(2) + '</td>' +
        '<td class="num green">' + (kwh*rate).toFixed(2) + ' ₽</td></tr>';
    }
    html += '</tbody></table>';
    $('main').innerHTML = html;
  }

  function renderSettings() {
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">Параметры</div></div><div class="device-name">Сохраняются автоматически</div></div>' +
      '<div class="settings-grid">' +
        '<div class="field-box"><label>Тариф Т1, ₽ / кВт·ч</label><input type="number" id="setTariff" value="' + settings.tariff + '" step="0.01"></div>' +
        '<div class="field-box"><label>КПД блока питания (DC → AC)</label><select id="setEff">' +
          '<option value="0.82"' + (settings.psuEff==0.82?' selected':'') + '>80+ White (~82%)</option>' +
          '<option value="0.85"' + (settings.psuEff==0.85?' selected':'') + '>80+ Bronze (~85%)</option>' +
          '<option value="0.90"' + (settings.psuEff==0.90?' selected':'') + '>80+ Gold (~90%)</option>' +
          '<option value="0.92"' + (settings.psuEff==0.92?' selected':'') + '>80+ Platinum (~92%)</option>' +
          '<option value="0.94"' + (settings.psuEff==0.94?' selected':'') + '>80+ Titanium (~94%)</option>' +
        '</select></div>' +
        '<div class="field-box"><label>Плата / VRM / вентиляторы (DC, Вт)</label><input type="number" id="setBoard" value="' + settings.boardWatts + '" step="1"></div>' +
        '<div class="field-box"><label>Монитор + периферия (AC, Вт)</label><input type="number" id="setExt" value="' + settings.extWatts + '" step="1"></div>' +
        '<div class="field-box"><label>Тариф пик (7–10, 17–21)</label><input type="number" id="setPeak" value="' + settings.tariffPeak + '" step="0.01"></div>' +
        '<div class="field-box"><label>Тариф ночь (23–7)</label><input type="number" id="setNight" value="' + settings.tariffNight + '" step="0.01"></div>' +
        '<div class="field-box" style="grid-column:1/-1;"><label>WebSocket к Rust-ядру (wattledger-service) — JSON {cpu_w, gpu_w}</label><input type="text" id="setWs" value="' + settings.wsUrl + '"></div>' +
      '</div>' +
      '<div style="margin-top:12px; display:flex; gap:8px;">' +
        '<button class="pill-btn" id="btnSaveSettings">Сохранить</button>' +
        '<button class="pill-btn" id="btnReconnect">Подключить WebSocket</button>' +
        '<button class="pill-btn" id="btnGenHistory">Запросить историю из службы</button>' +
      '</div>';

    $('btnSaveSettings').addEventListener('click', function() {
      settings.tariff = parseFloat($('setTariff').value) || 5;
      settings.psuEff = parseFloat($('setEff').value) || 0.9;
      settings.boardWatts = parseFloat($('setBoard').value) || 35;
      settings.extWatts = parseFloat($('setExt').value) || 45;
      settings.tariffPeak = parseFloat($('setPeak').value) || 6.5;
      settings.tariffNight = parseFloat($('setNight').value) || 3.2;
      settings.wsUrl = $('setWs').value;
    pushSettingsToService();
      renderSidebar();
      renderMain();
    });
    $('btnReconnect').addEventListener('click', connectWS);
    $('btnGenHistory').addEventListener('click', function() {
  if (state.wsConnected) { requestHistory(); }
  renderHistory();
  renderSidebar();
});
  }

  // ===== Перерисовка графиков текущего вида =====
  function redrawCurrentCharts() {
    var hist = state.live;
    if (hist.length < 2) return;

    if (state.view === 'gpu') {
      var g = HW.gpu;
      var s3d = [], sCopy = [], sComp = [], sV1 = [], sV2 = [];
      for (var i = 0; i < hist.length; i++) {
        s3d.push(Math.max(0, Math.min(100, g.engine3d + Math.sin(i / 3) * 6)));
        sCopy.push(Math.max(0, Math.min(100, g.engineCopy + Math.sin(i / 5) * 2)));
        sComp.push(Math.max(0, Math.min(100, g.engineCompute + Math.cos(i / 4) * 7)));
        sV1.push(15.1 + Math.random() * 0.2);
        sV2.push(1.1 + Math.random() * 0.05);
      }
      drawChart('g3d', s3d, '#f43f5e', { maxV:100, minV:0 });
      drawChart('gcopy', sCopy, '#f43f5e', { maxV:100, minV:0 });
      drawChart('gcomp', sComp, '#f43f5e', { maxV:100, minV:0 });
      drawChart('gvram1', sV1, '#f43f5e', { maxV:16, minV:0, rows:2 });
      drawChart('gvram2', sV2, '#f43f5e', { maxV:16, minV:0, rows:2 });
    } else if (state.view === 'cpu') {
      for (var c = 0; c < 16; c++) {
        var arr = [];
        var base = 55 + Math.sin(c * 1.7) * 25;
        for (var k = 0; k < hist.length; k++) arr.push(Math.max(5, Math.min(100, base + Math.sin(k + c) * 14)));
        drawChart('core' + c, arr, '#38bdf8', { maxV:100, minV:0, cols:5, rows:2 });
      }
    } else if (state.view === 'energy') {
      var sAc = [], sDc = [];
      for (var e = 0; e < hist.length; e++) { sAc.push(hist[e].acW); sDc.push(hist[e].dcW); }
      drawChart('enAcChart', sAc, '#fbbf24', { maxV: Math.max(520, totalAcW()*1.3), minV:0 });
      drawChart('enDcChart', sDc, '#38bdf8', { maxV: Math.max(420, totalDcW()*1.3), minV:0 });
    } else if (state.view === 'history') {
      drawHistoryChart();
    }
  }

  // ===== Обновление живых цифр без пересборки DOM =====
  function updateLiveNumbers() {
    var rate = currentRate();
    var dc = totalDcW();
    var ac = totalAcW();

    if (state.view === 'gpu') {
      if ($('gpuLoadVal')) $('gpuLoadVal').textContent = HW.gpu.load + ' %';
      if ($('gpuTempVal')) $('gpuTempVal').textContent = (HW.gpu.temp === null ? '— °C' : HW.gpu.temp + ' °C');
      if ($('gpuFanVal')) $('gpuFanVal').textContent = HW.gpu.fan + ' RPM';
      if ($('gpuCoreFreqVal')) $('gpuCoreFreqVal').textContent = HW.gpu.coreFreq + ' MHz';
      if ($('gpuWattVal')) $('gpuWattVal').textContent = HW.gpu.watts + ' W';
      if ($('gpuAcVal')) $('gpuAcVal').textContent = '≈ ' + (HW.gpu.watts / settings.psuEff).toFixed(0) + ' Вт AC';
      if ($('gpuRubVal')) $('gpuRubVal').textContent = (HW.gpu.watts / settings.psuEff / 1000 * rate).toFixed(2) + ' ₽/ч';
      if ($('gpuTodayVal')) $('gpuTodayVal').textContent = (state.todayKwh * 1000).toFixed(0);
      if ($('lbl3d')) $('lbl3d').textContent = HW.gpu.engine3d + '%';
      if ($('lblCopy')) $('lblCopy').textContent = HW.gpu.engineCopy + '%';
      if ($('lblComp')) $('lblComp').textContent = HW.gpu.engineCompute + '%';
    } else if (state.view === 'cpu') {
      if ($('cpuLoadVal')) $('cpuLoadVal').textContent = HW.cpu.load + ' %';
      if ($('cpuFreqVal')) $('cpuFreqVal').textContent = HW.cpu.freq.toFixed(2).replace('.',',') + ' GHz';
      if ($('cpuTempVal')) $('cpuTempVal').textContent = (HW.cpu.temp === null ? '— °C' : HW.cpu.temp + ' °C');
      if ($('cpuWattVal')) $('cpuWattVal').textContent = HW.cpu.watts + ' W';
      if ($('cpuAcVal')) $('cpuAcVal').textContent = '≈ ' + (HW.cpu.watts / settings.psuEff).toFixed(0) + ' Вт AC';
      if ($('cpuRubVal')) $('cpuRubVal').textContent = (HW.cpu.watts / settings.psuEff / 1000 * rate).toFixed(2) + ' ₽/ч';
    } else if (state.view === 'energy') {
      if ($('enAcLbl')) $('enAcLbl').textContent = ac.toFixed(1) + ' W';
      if ($('enDcLbl')) $('enDcLbl').textContent = dc.toFixed(1) + ' W';
      if ($('enNowAc')) $('enNowAc').textContent = ac.toFixed(1) + ' W';
      if ($('enNowDc')) $('enNowDc').textContent = 'DC: ' + dc.toFixed(1) + ' W · КПД ' + (settings.psuEff*100).toFixed(0) + '%';
      if ($('enTodayKwh')) $('enTodayKwh').textContent = state.todayKwh.toFixed(3) + ' кВт·ч';
      if ($('enTodayRub')) $('enTodayRub').textContent = (state.todayKwh * rate).toFixed(2) + ' ₽';
      if ($('ehAc')) $('ehAc').textContent = ac.toFixed(0);
      if ($('ehRub')) $('ehRub').textContent = (ac/1000*rate).toFixed(2);
      if ($('ehDcAc')) $('ehDcAc').textContent = (dc/settings.psuEff).toFixed(1);
      if ($('ehExt')) $('ehExt').textContent = settings.extWatts.toFixed(0);
      if ($('enTbody')) $('enTbody').innerHTML = buildEnergyTbody(dc, ac, rate);
    }
  }

  // ===== Виджет =====
  function updateWidget(acW) {
    var rate = currentRate();
    var h = state.hist;
    var prevDay = h.days.length >= 2 ? h.days[h.days.length - 2].kwh : null;
    var prevMonth = h.months.length >= 2 ? h.months[h.months.length - 2].kwh : null;
    var yearKwh = 0;
    for (var i = 0; i < h.months.length; i++) yearKwh += h.months[i].kwh;

    if ($('wAc')) {
      $('wAc').textContent = acW.toFixed(0);
      $('wTime').textContent = new Date().toLocaleTimeString('ru-RU');
      $('wTodayKwh').textContent = state.todayKwh.toFixed(3);
      $('wTodayRub').textContent = (state.todayKwh * rate).toFixed(2);
      $('wPrevDayKwh').textContent = fmt(prevDay,2);
      $('wPrevDayRub').textContent = (prevDay === null ? '—' : (prevDay * rate).toFixed(2));
      $('wMonthKwh').textContent = fmt(prevMonth,1);
      $('wMonthRub').textContent = (prevMonth === null ? '—' : (prevMonth * rate).toFixed(1));
      $('wYearKwh').textContent = yearKwh.toFixed(0);
      $('wYearRub').textContent = (yearKwh * rate).toFixed(0);
    }

    var c = $('wSpark');
    if (c) {
      var ctx = c.getContext('2d');
      var W = c.width, H = c.height;
      ctx.clearRect(0, 0, W, H);
      var vals = [];
      for (var k = Math.max(0, state.live.length - 30); k < state.live.length; k++) vals.push(state.live[k].acW);
      if (vals.length > 1) {
        var maxV = Math.max.apply(null, vals.concat([100])) * 1.15;
        ctx.beginPath();
        for (var v = 0; v < vals.length; v++) {
          var x = (v / (vals.length - 1)) * W;
          var y = H - (vals[v] / maxV) * (H - 6) - 3;
          if (v === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
        }
        ctx.strokeStyle = '#fbbf24'; ctx.lineWidth = 1.8; ctx.stroke();
        ctx.lineTo(W, H); ctx.lineTo(0, H); ctx.closePath();
        var g = ctx.createLinearGradient(0, 0, 0, H);
        g.addColorStop(0, 'rgba(251,191,36,0.4)');
        g.addColorStop(1, 'rgba(251,191,36,0.02)');
        ctx.fillStyle = g; ctx.fill();
      }
    }
  }

  // ===== Тик (1 секунда) =====
  function tick() {
    var now = performance.now();
    var dt = (now - state.lastTick) / 1000;
    if (dt <= 0 || dt > 10) dt = 1;
    state.lastTick = now;

    if (!state.wsConnected) {
      HW.cpu.watts = Math.round(Math.max(45, Math.min(135, 95 + (Math.random() - 0.5) * 10)));
      HW.cpu.freq = +(4.43 + (Math.random() - 0.5) * 0.1).toFixed(2);
      HW.cpu.load = Math.round(Math.max(25, Math.min(95, 61 + (Math.random() - 0.5) * 12)));
      HW.cpu.temp = Math.round(Math.max(55, Math.min(78, 65 + (Math.random() - 0.5) * 4)));
      HW.gpu.watts = Math.round(Math.max(60, Math.min(165, 128 + (Math.random() - 0.5) * 14)));
      HW.gpu.temp = Math.round(Math.max(44, Math.min(68, 52 + (Math.random() - 0.5) * 4)));
      HW.gpu.fan = Math.round(805 + (Math.random() - 0.5) * 50);
      HW.gpu.coreFreq = Math.round(2638 + (Math.random() - 0.5) * 60);
      HW.gpu.load = Math.round(Math.max(55, Math.min(99, 91 + (Math.random() - 0.5) * 6)));
    }

    var acW = totalAcW();
    var dcW = totalDcW();

    // Интегрирование энергии: Вт * сек / 3600000 = кВт·ч
    state.todayKwh += (acW * dt) / 3600000;
    state.sessionSec += dt;

    state.live.push({ t: now, cpuW: HW.cpu.watts, gpuW: HW.gpu.watts, acW: acW, dcW: dcW });
    if (state.live.length > 120) state.live.shift();

    updateLiveNumbers();
    redrawCurrentCharts();
    drawMiniSparks();
    updateWidget(acW);
  }

  // ===== WebSocket к Rust-ядру =====
  function wsSend(obj) {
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
    HW.cpu.temp = (d.cpu.temp_c === null || d.cpu.temp_c === undefined || d.cpu.temp_c === 0) ? null : Math.round(d.cpu.temp_c);
    touched = true;
  }
  var g = Array.isArray(d.gpu) ? d.gpu[0] : d.gpu;
  if (g) {
    HW.gpu.watts = Math.round(g.board_w || 0);
    HW.gpu.load = Math.round(g.load_pct || 0);
    HW.gpu.temp = (g.temp_c === null || g.temp_c === undefined || g.temp_c === 0) ? null : Math.round(g.temp_c);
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

function connectWS() {
    var url = settings.wsUrl;
    if (!url) { alert('Укажите ws:// адрес'); return; }
    try {
      var ws = new WebSocket(url);
      ws.onopen = function() {
        state.ws = ws; state.wsConnected = true;
      wsSend({ cmd: 'history_list', days: 31, months: 12, years: 3 });
      wsSend({ cmd: 'get_config' });
      };
      ws.onmessage = function(ev) {
      var d;
      try { d = JSON.parse(ev.data); } catch (e) { return; }
      applyWsMessage(d);
    };
      ws.onclose = function() { state.wsConnected = false; state.ws = null; };
      ws.onerror = function() { alert('Не удалось подключиться к ' + url + '. Оставлена симуляция датчиков WattLedger.'); state.wsConnected = false; };
    } catch(e) { alert('Ошибка WebSocket: ' + e.message); }
  }

  function syncToolbar() {
    var btns = document.querySelectorAll('.toolbar-left .icon-btn');
    for (var i = 0; i < btns.length; i++) {
      var v = btns[i].getAttribute('data-view');
      btns[i].classList.toggle('active', v === state.view);
    }
  }

  // ===== Инициализация =====
  function init() {
  if (/[?&]mode=widget/.test(location.search)) {
    document.documentElement.classList.add('widget-mode');
    document.body.classList.add('widget-mode');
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
  } else {
    var wp2 = document.getElementById('widgetPopup');
    if (wp2 && wp2.parentNode) wp2.parentNode.removeChild(wp2);
    var bt = document.getElementById('btnWidgetTop');
    if (bt) bt.style.display = 'none';
  }

    // Заполняем стартовую историю live
    for (var i = 0; i < 40; i++) {
      state.live.push({
        t: performance.now() - i * 1000,
        cpuW: 95 + (Math.random() - 0.5) * 8,
        gpuW: 128 + (Math.random() - 0.5) * 10,
        acW: 350 + (Math.random() - 0.5) * 20,
        dcW: 270 + (Math.random() - 0.5) * 15
      });
    }

    // Обработчики тулбара
    var tbtns = document.querySelectorAll('.toolbar-left .icon-btn');
    for (var j = 0; j < tbtns.length; j++) {
      tbtns[j].addEventListener('click', function() {
        state.view = this.getAttribute('data-view');
        if (state.view === 'gpu' || state.view === 'cpu') state.selected = state.view;
        else if (state.view === 'energy') state.selected = 'energy';
        syncToolbar();
        renderSidebar();
        renderMain();
      });
    }

    // Кнопки
    function requestWidget() { if (window.chrome && window.chrome.webview) { window.chrome.webview.postMessage('show_widget'); } }
    $('btnToggleWidget').addEventListener('click', requestWidget);
    $('btnWidgetTop').addEventListener('click', requestWidget);
    $('btnSnapshot').addEventListener('click', function() {
      state.todayKwh += totalAcW() / 3600000;
      tick();
    });

    connectWS();


    renderSidebar();


    renderMain();


    updateWidget(totalAcW());

    setInterval(tick, 1000);
    window.addEventListener('resize', redrawCurrentCharts);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function() {
      try { init(); } catch(e) { showError(e.message + '\n' + e.stack); }
    });
  } else {
    try { init(); } catch(e) { showError(e.message + '\n' + e.stack); }
  }
})();
