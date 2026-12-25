
(function() {
  'use strict';
  var $ = function(id) { return document.getElementById(id); };
  var isWidgetMode = location.search.indexOf('mode=widget') !== -1;
  if (isWidgetMode) document.body.classList.add('widget-mode');

  function pad2(n) { return n < 10 ? '0' + n : '' + n; }

  var HW = {
    cpu: { id:'cpu', name:'AMD Ryzen 7 5800X', load:61, freq:4.43, temp:65, watts:95, baseFreq:3.40, source:'RAPL / AMD SMU (PawnIO)' },
    ram: { id:'ram', name:'32 GB DDR4', used:'30,4 / 31,9 GB (95%)', watts:9.0 },
    gpu: {
      id:'gpu', name:'AMD Radeon RX 7800 XT', load:91, coreFreq:2638, memFreq:2425, volt:1.083,
      temp:52, fan:805, watts:128, vramDedicated:'15,1 / 15,8 GB', vramShared:'1,1 / 16,0 GB',
      engine3d:14, engineCopy:3, engineCompute:91, driver:'32.0.32031.5009', driverDate:'2026-12-13',
      dx:'12 (FL 12.2)', maxTemp:'110 °C', engines:7, maxCoreFreq:'2 254 MHz', source:'AMD ADL - плата'
    },
    disks: [
      { id:'d0', title:'Диск 0 (D:)', name:'WDC WD10EZEX-08W...', type:'HDD (SATA)', load:0, temp:null, idle:5.5, active:9.0 },
      { id:'d1', title:'Диск 1 (E:)', name:'120GB SSD', type:'SSD (SATA)', load:0, temp:null, idle:0.8, active:2.5 },
      { id:'d2', title:'Диск 2 (F:)', name:'WDC WD1600BEVT-22...', type:'HDD (SATA)', load:0, temp:null, idle:4.5, active:8.0 },
      { id:'d3', title:'Диск 3 (G:)', name:'WDC WD10EZEX-08W...', type:'HDD (SATA)', load:0, temp:null, idle:5.5, active:9.0 },
      { id:'d4', title:'Диск 4 (C:)', name:'WD_BLACK SN770 250...', type:'SSD (NVMe)', load:7, temp:49, idle:2.2, active:6.5 },
      { id:'d5', title:'Диск 5 (X:)', name:'ARDOR GAMING m.2...', type:'SSD (NVMe)', load:30, temp:47, idle:2.5, active:7.0 }
    ],
    eth: { id:'eth', name:'Intel I211 Gigabit', watts:1.5 }
  };

  var settings = {
    tariff: 5.00, tariffPeak: 6.50, tariffNight: 3.20, useZones: false,
    psuModel: '80+ Gold 750W', psuCapacity: 750, psuEff: 0.90,
    boardWatts: 35.0, extWatts: 45.0,
    wsUrl: 'ws://127.0.0.1:8765'
  };

  var state = {
    view:'energy', subTab:'overview', selected:'energy', historyTab:'day',
    live:[], todayKwh:0, lastTick:performance.now(),
    ws:null, wsConnected:false,
    energyRange:60,
    seriesVisible:{ cpu:true, gpu:true, other:true, psuLoss:true, ext:true, ac:true },
    hist:{ days:[], months:[] }
  };

  function currentRate(d) {
    d = d || new Date();
    if (!settings.useZones) return settings.tariff;
    var h = d.getHours();
    if ((h >= 7 && h < 10) || (h >= 17 && h < 21)) return settings.tariffPeak;
    if (h >= 23 || h < 7) return settings.tariffNight;
    return settings.tariff;
  }
  function diskW(d) { return typeof d.watts === 'number' ? d.watts : d.idle + (d.active - d.idle) * (d.load / 100); }
  function allDisksW() { var s=0; for (var i=0;i<HW.disks.length;i++) s+=diskW(HW.disks[i]); return s; }
  function totalDcW() { return HW.cpu.watts + HW.gpu.watts + HW.ram.watts + allDisksW() + HW.eth.watts + settings.boardWatts; }
  function acSystemW() { return totalDcW() / settings.psuEff; }
  function psuLossW() { return acSystemW() - totalDcW(); }
  function totalAcW() { return acSystemW() + settings.extWatts; }

  function renderSidebar() {
    var el = $('sidebar'); if (!el) return;
    var items = [
      { id:'cpu', title:'CPU', sub:HW.cpu.name, color:'#38bdf8' },
      { id:'ram', title:'Память', sub:HW.ram.name, color:'#818cf8' },
      { id:'d0', title:HW.disks[0].title, sub:HW.disks[0].name, color:'#f59e0b' },
      { id:'d1', title:HW.disks[1].title, sub:HW.disks[1].name, color:'#f59e0b' },
      { id:'d2', title:HW.disks[2].title, sub:HW.disks[2].name, color:'#f59e0b' },
      { id:'d3', title:HW.disks[3].title, sub:HW.disks[3].name, color:'#f59e0b' },
      { id:'d4', title:HW.disks[4].title, sub:HW.disks[4].name, color:'#f59e0b' },
      { id:'d5', title:HW.disks[5].title, sub:HW.disks[5].name, color:'#f59e0b' },
      { id:'eth', title:'Ethernet', sub:HW.eth.name, color:'#4ade80' },
      { id:'gpu', title:'GPU 0', sub:HW.gpu.name, color:'#f43f5e' },
      { id:'energy', title:'Энергоучёт', sub:'AC из розетки · БП · ₽', color:'#fbbf24', ac:true }
    ];
    var html = '';
    for (var i=0;i<items.length;i++) {
      var it = items[i];
      html += '<div class="comp-item ' + (it.id===state.selected?'active':'') + '" data-comp="'+it.id+'">' +
        '<div class="comp-info"><div class="comp-title">'+it.title+(it.ac?'<span class="ac-badge">AC</span>':'')+'</div>' +
        '<div class="comp-sub">'+it.sub+'</div><div class="comp-sub2" id="sb-'+it.id+'"></div></div>' +
        '<canvas class="mini-canvas" width="82" height="42" data-spark="'+it.id+'"></canvas></div>';
    }
    el.innerHTML = html;
    var nodes = el.querySelectorAll('.comp-item');
    for (var j=0;j<nodes.length;j++) {
      nodes[j].addEventListener('click', function() {
        var id = this.getAttribute('data-comp');
        state.selected = id;
        state.view = (id==='cpu'||id==='gpu'||id==='energy') ? id : 'components';
        renderSidebar(); renderMain(); syncToolbar();
      });
    }
    updateSidebarTexts(); drawMiniSparks();
  }

  function updateSidebarTexts() {
    var rate = currentRate();
    if ($('sb-cpu')) $('sb-cpu').textContent = HW.cpu.load+'% '+HW.cpu.freq.toFixed(2).replace('.',',')+' GHz · '+HW.cpu.watts+' W';
    if ($('sb-ram')) $('sb-ram').textContent = HW.ram.used+' · '+HW.ram.watts.toFixed(1)+' W';
    for (var i=0;i<HW.disks.length;i++) {
      var d=HW.disks[i], el=$('sb-'+d.id);
      if (el) el.textContent = d.type+' '+d.load+'%'+(d.temp?' '+d.temp+' °C':'');
    }
    if ($('sb-eth')) $('sb-eth').textContent = HW.eth.watts.toFixed(1)+' W';
    if ($('sb-gpu')) $('sb-gpu').textContent = HW.gpu.load+'% '+HW.gpu.temp+' °C · '+HW.gpu.watts+' W';
    if ($('sb-energy')) $('sb-energy').textContent = totalAcW().toFixed(0)+' Вт · потери БП '+psuLossW().toFixed(0)+' Вт · '+(totalAcW()/1000*rate).toFixed(2)+' ₽/ч';
  }

  function drawMiniSparks() {
    var cs = document.querySelectorAll('canvas[data-spark]');
    for (var i=0;i<cs.length;i++) {
      var c=cs[i], id=c.getAttribute('data-spark'), ctx=c.getContext('2d'), W=c.width, H=c.height;
      ctx.clearRect(0,0,W,H);
      var color = id==='cpu'?'#38bdf8':id==='gpu'?'#f43f5e':id==='ram'?'#818cf8':id==='eth'?'#4ade80':id==='energy'?'#fbbf24':'#f59e0b';
      var vals=[];
      for (var k=Math.max(0,state.live.length-24);k<state.live.length;k++) {
        var p=state.live[k];
        vals.push(id==='cpu'?p.cpuW:id==='gpu'?p.gpuW:id==='energy'?p.acW:5);
      }
      if (vals.length<2) continue;
      var maxV=Math.max.apply(null, vals.concat([10]))*1.15;
      ctx.beginPath();
      for (var v=0;v<vals.length;v++) {
        var x=(v/(vals.length-1))*W, y=H-(vals[v]/maxV)*(H-6)-3;
        if(v===0)ctx.moveTo(x,y);else ctx.lineTo(x,y);
      }
      ctx.strokeStyle=color; ctx.lineWidth=1.6; ctx.stroke();
      ctx.lineTo(W,H);ctx.lineTo(0,H);ctx.closePath();
      var g=ctx.createLinearGradient(0,0,0,H);
      g.addColorStop(0,color+'55'); g.addColorStop(1,color+'05');
      ctx.fillStyle=g; ctx.fill();
    }
  }

  function drawChart(id, series, color, opts) {
    opts = opts || {};
    var c = $(id); if (!c) return;
    var r = c.getBoundingClientRect(); if (r.width < 20) return;
    var W = Math.floor(r.width), H = Math.floor(r.height);
    c.width = W; c.height = H;
    var ctx = c.getContext('2d'); ctx.clearRect(0,0,W,H);
    ctx.strokeStyle='#222228'; ctx.lineWidth=1;
    for (var i=1;i<(opts.cols||8);i++){var x=W/(opts.cols||8)*i;ctx.beginPath();ctx.moveTo(x,0);ctx.lineTo(x,H);ctx.stroke();}
    for (var j=1;j<(opts.rows||3);j++){var y=H/(opts.rows||3)*j;ctx.beginPath();ctx.moveTo(0,y);ctx.lineTo(W,y);ctx.stroke();}
    if (!series || series.length<2) return;
    var maxV = opts.maxV || Math.max.apply(null, series.concat([10]))*1.12;
    var minV = opts.minV || 0;
    ctx.beginPath();
    for (var s=0;s<series.length;s++) {
      var px=(s/(series.length-1))*W, py=H-((series[s]-minV)/(maxV-minV||1))*(H-10)-5;
      if(s===0)ctx.moveTo(px,py);else ctx.lineTo(px,py);
    }
    ctx.lineTo(W,H);ctx.lineTo(0,H);ctx.closePath();
    var grad=ctx.createLinearGradient(0,0,0,H);
    grad.addColorStop(0,color+'55'); grad.addColorStop(1,color+'04');
    ctx.fillStyle=grad; ctx.fill();
    ctx.beginPath();
    for (var s2=0;s2<series.length;s2++) {
      var px2=(s2/(series.length-1))*W, py2=H-((series[s2]-minV)/(maxV-minV||1))*(H-10)-5;
      if(s2===0)ctx.moveTo(px2,py2);else ctx.lineTo(px2,py2);
    }
    ctx.strokeStyle=color; ctx.lineWidth=1.8; ctx.stroke();
  }

  // ====== ГЛАВНЫЕ ЭКРАНЫ ======
  function renderMain() {
    if (state.view==='gpu') renderGpu();
    else if (state.view==='cpu') renderCpu();
    else if (state.view==='energy') renderEnergy();
    else if (state.view==='history') renderHistory();
    else if (state.view==='components') renderComponents();
    else if (state.view==='settings') renderSettings();
  }

  function renderGpu() {
    var g=HW.gpu, rate=currentRate(), gpuAc=g.watts/settings.psuEff;
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">GPU 0</div>' +
      '<div class="sub-tabs"><div class="sub-tab active">Обзор</div></div></div><div class="device-name">'+g.name+'</div></div>' +
      '<div class="chart-row-3">' +
        '<div class="chart-box"><div class="chart-head"><span>3D</span><b>'+g.engine3d+'%</b></div><canvas class="chart-canvas" id="g3d"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Copy</span><b>'+g.engineCopy+'%</b></div><canvas class="chart-canvas" id="gcopy"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Compute 0</span><b>'+g.engineCompute+'%</b></div><canvas class="chart-canvas" id="gcomp"></canvas></div>' +
      '</div>' +
      '<div class="chart-row-2">' +
        '<div class="chart-box"><div class="chart-head"><span>Выделенная память GPU</span><b>'+g.vramDedicated+'</b></div><canvas class="chart-canvas tall" id="gvram1"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Общая память GPU</span><b>'+g.vramShared+'</b></div><canvas class="chart-canvas tall" id="gvram2"></canvas></div>' +
      '</div>' +
      '<div class="stats-grid">' +
        '<div class="stat-cell"><div class="s-label">Загрузка</div><div class="s-val pink">'+g.load+' %</div></div>' +
        '<div class="stat-cell"><div class="s-label">Температура</div><div class="s-val">'+(g.temp?g.temp+' °C':'— °C')+'</div></div>' +
        '<div class="stat-cell"><div class="s-label">Вентилятор</div><div class="s-val">'+g.fan+' RPM</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота ядра</div><div class="s-val">'+g.coreFreq+' MHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Мощность платы</div><div class="s-val pink">'+g.watts+' W</div><div class="s-sub">≈ '+gpuAc.toFixed(0)+' Вт AC</div></div>' +
        '<div class="stat-cell"><div class="s-label">Стоимость GPU</div><div class="s-val green">'+(gpuAc/1000*rate).toFixed(2)+' ₽/ч</div></div>' +
        '<div class="stat-cell"><div class="s-label">Напряжение</div><div class="s-val">'+g.volt.toFixed(3).replace('.',',')+' V</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота памяти</div><div class="s-val">'+g.memFreq+' MHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Драйвер</div><div class="s-val" style="font-size:12px">'+g.driver+'</div></div>' +
        '<div class="stat-cell"><div class="s-label">DirectX</div><div class="s-val">'+g.dx+'</div></div>' +
      '</div>' +
      '<div class="chart-row-2" style="margin-top:12px">' +
        '<div class="chart-box"><div class="chart-head"><span>Мощность GPU (ADL), Вт</span><b>'+g.watts+' W</b></div><canvas class="chart-canvas tall" id="gpuWattChart"></canvas></div>' +
        '<div class="chart-box"><div class="chart-head"><span>Источник</span><b>'+g.source+'</b></div>' +
          '<div style="font-size:12px;color:var(--muted);padding:8px 2px;line-height:1.6">' +
          'Дата драйвера: <b>'+g.driverDate+'</b><br>Макс. темп.: <b>'+g.maxTemp+'</b><br>Механизмы: <b>'+g.engines+'</b><br>Макс. частота ядра: <b>'+g.maxCoreFreq+'</b>' +
          '</div></div>' +
      '</div>';
    drawGpuCharts();
  }

  function renderCpu() {
    var c=HW.cpu, rate=currentRate(), cpuAc=c.watts/settings.psuEff;
    var cores='';
    for (var i=0;i<16;i++) {
      var l=Math.round(55+Math.sin(i*1.7)*25);
      cores += '<div class="chart-box"><div class="chart-head"><span>'+i+' · '+c.freq.toFixed(2).replace('.',',')+' GHz</span><b>'+l+'%</b></div><canvas class="chart-canvas core" id="core'+i+'"></canvas></div>';
    }
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">CPU</div><div class="sub-tabs"><div class="sub-tab active">Обзор</div></div></div><div class="device-name">'+c.name+'</div></div>' +
      '<div class="chart-row-4">'+cores+'</div>' +
      '<div class="stats-grid">' +
        '<div class="stat-cell"><div class="s-label">Загрузка</div><div class="s-val cyan">'+c.load+' %</div></div>' +
        '<div class="stat-cell"><div class="s-label">Частота</div><div class="s-val">'+c.freq.toFixed(2).replace('.',',')+' GHz</div></div>' +
        '<div class="stat-cell"><div class="s-label">Температура</div><div class="s-val">'+(c.temp?c.temp+' °C':'— °C')+'</div></div>' +
        '<div class="stat-cell"><div class="s-label">Мощность</div><div class="s-val cyan">'+c.watts+' W</div><div class="s-sub">≈ '+cpuAc.toFixed(0)+' Вт AC</div></div>' +
        '<div class="stat-cell"><div class="s-label">Стоимость CPU</div><div class="s-val green">'+(cpuAc/1000*rate).toFixed(2)+' ₽/ч</div></div>' +
      '</div>';
    for (var k=0;k<16;k++) {
      var arr=[]; var base=55+Math.sin(k*1.7)*25;
      for (var m=0;m<Math.max(10,state.live.length);m++) arr.push(Math.max(5,Math.min(100,base+Math.sin(m+k)*14)));
      drawChart('core'+k, arr, '#38bdf8', {maxV:100,minV:0,cols:5,rows:2});
    }
  }

  // ====== ЭНЕРГОУЧЁТ: ОДИН КАСТОМИЗИРУЕМЫЙ ГРАФИК + БЛОК ПСУ ======
  function renderEnergy() {
    var dc=totalDcW(), acSys=acSystemW(), loss=psuLossW(), ac=totalAcW(), rate=currentRate();
    var psuLoadPct = (dc / settings.psuCapacity) * 100;

    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">Энергоучёт</div></div>' +
      '<div class="device-name">Баланс DC → AC · БП · Тариф '+rate.toFixed(2)+' ₽/кВт·ч</div></div>' +

      '<div class="energy-hero">' +
        '<div class="eh-card"><div class="eh-label">Сейчас из розетки</div>' +
          '<div class="eh-watts"><span id="ehAcW">'+ac.toFixed(1)+'</span> Вт (AC)</div>' +
          '<div class="eh-rub">= <span id="ehRubH">'+(ac/1000*rate).toFixed(2)+'</span> ₽/час</div>' +
          '<div class="eh-sub">Системный блок: <b>'+dc.toFixed(1)+' Вт DC → '+acSys.toFixed(1)+' Вт AC</b><br>Монитор/периферия: <b>'+settings.extWatts.toFixed(1)+' Вт AC</b></div></div>' +
        '<div class="eh-card"><div class="eh-label">Потери блока питания (нагрев)</div>' +
          '<div class="eh-watts" style="color:var(--orange)"><span id="ehPsuLossW">'+loss.toFixed(1)+'</span> Вт</div>' +
          '<div class="eh-rub">≈ <span id="ehPsuLossRub">'+(loss/1000*rate).toFixed(2)+'</span> ₽/час</div>' +
          '<div class="eh-sub">При КПД '+Math.round(settings.psuEff*100)+'% разница между DC и AC уходит в тепло БП.</div></div>' +
        '<div class="eh-card"><div class="eh-label">Сегодня накоплено</div>' +
          '<div class="eh-watts" style="color:var(--cyan)"><span id="ehTodayKwh">'+state.todayKwh.toFixed(3)+'</span> кВт·ч</div>' +
          '<div class="eh-rub"><span id="ehTodayRub">'+(state.todayKwh*rate).toFixed(2)+'</span> ₽</div>' +
          '<div class="eh-sub">Пред. день: <b id="ehPrevDay">—</b><br>Месяц: <b id="ehPrevMonth">—</b></div></div>' +
      '</div>' +

      // ОДИН широкий кастомизируемый график
      '<div class="chart-box" style="padding:10px 12px 8px;">' +
        '<div class="chart-head" style="margin-bottom:8px;">' +
          '<div><b>Энергопотребление во времени</b> <span style="color:var(--muted);font-weight:400">(стек DC + потери БП + периферия, линия — всего из розетки AC)</span></div>' +
          '<div class="chart-toolbar">' +
            '<span class="chip active" data-series="cpu" style="color:#38bdf8">CPU</span>' +
            '<span class="chip active" data-series="gpu" style="color:#f43f5e">GPU</span>' +
            '<span class="chip active" data-series="other" style="color:#818cf8">Память+Диски</span>' +
            '<span class="chip active" data-series="psuLoss" style="color:#fb923c">Потери БП</span>' +
            '<span class="chip active" data-series="ext" style="color:#fbbf24">Периферия</span>' +
            '<span class="chip active" data-series="ac" style="color:#4ade80">AC всего</span>' +
            '<span style="width:8px"></span>' +
            '<button class="range-btn" data-range="60">60 с</button>' +
            '<button class="range-btn active" data-range="300">5 мин</button>' +
            '<button class="range-btn" data-range="900">15 мин</button>' +
            '<button class="range-btn" data-range="3600">1 ч</button>' +
          '</div>' +
        '</div>' +
        '<div style="position:relative;">' +
          '<canvas class="chart-canvas energy-big" id="energyMainChart"></canvas>' +
          '<div class="chart-tooltip" id="energyTooltip"></div>' +
        '</div>' +
        '<div class="chart-foot"><span>Наведите курсор на график для расшифровки</span><span id="energyRangeLabel">окно: 5 мин</span></div>' +
      '</div>' +

      // БЛОК ПРО БЛОК ПИТАНИЯ
      '<div class="psu-card">' +
        '<div class="psu-head"><div class="psu-title">🔌 Блок питания (PSU)</div>' +
          '<div class="psu-model" id="psuModelLabel">'+settings.psuModel+' · КПД '+Math.round(settings.psuEff*100)+'% · макс. '+settings.psuCapacity+' Вт</div></div>' +
        '<div class="psu-grid">' +
          '<div class="psu-kpi"><div class="l">Нагрузка на БП (DC)</div><div class="v cyan" id="psuLoadVal">'+dc.toFixed(1)+' Вт ('+psuLoadPct.toFixed(1)+'%)</div><div class="s">из '+settings.psuCapacity+' Вт номинала</div></div>' +
          '<div class="psu-kpi"><div class="l">Вход БП из розетки (AC)</div><div class="v amber" id="psuAcVal">'+acSys.toFixed(1)+' Вт</div><div class="s">DC ÷ КПД ('+Math.round(settings.psuEff*100)+'%)</div></div>' +
          '<div class="psu-kpi"><div class="l">Потери на нагрев БП</div><div class="v" style="color:var(--orange)" id="psuLossVal">'+loss.toFixed(1)+' Вт</div><div class="s" id="psuLossRub">≈ '+(loss/1000*rate).toFixed(2)+' ₽/ч · '+(loss/1000*rate*24*365).toFixed(0)+' ₽/год (24/7)</div></div>' +
          '<div class="psu-kpi"><div class="l">Монитор + периферия</div><div class="v" id="psuExtVal">'+settings.extWatts.toFixed(1)+' Вт</div><div class="s">вне датчиков ПК (AC)</div></div>' +
        '</div>' +
        '<div class="psu-load-bar"><div class="psu-bar-dc" id="psuBarDc" style="width:'+Math.min(100,psuLoadPct)+'%"></div><div class="psu-bar-loss" id="psuBarLoss" style="width:'+Math.min(100,(loss/settings.psuCapacity)*100)+'%"></div></div>' +
        '<div class="psu-legend"><span><i style="background:var(--cyan)"></i>Полезная нагрузка DC ('+dc.toFixed(1)+' Вт)</span>' +
          '<span><i style="background:var(--orange)"></i>Потери БП ('+loss.toFixed(1)+' Вт)</span>' +
          '<span>Оптимальная зона нагрузки БП: 30–70% (сейчас '+psuLoadPct.toFixed(0)+'%)</span></div>' +
      '</div>' +

      '<div class="section-label" style="margin-top:14px;"><span>Разбивка по оборудованию</span><span>Доля DC</span></div>' +
      '<table class="argus-table"><thead><tr><th>Компонент</th><th>Источник</th><th class="num">DC, Вт</th><th class="num">AC с КПД, Вт</th><th class="num">₽/ч</th><th class="num">Доля</th></tr></thead><tbody id="energyTableBody"></tbody></table>';

    bindEnergyControls();
    updateEnergyTable();
    drawEnergyMainChart();
  }

  function bindEnergyControls() {
    var chips = document.querySelectorAll('.chip[data-series]');
    for (var i=0;i<chips.length;i++) {
      chips[i].addEventListener('click', function() {
        var s = this.getAttribute('data-series');
        state.seriesVisible[s] = !state.seriesVisible[s];
        this.classList.toggle('active', state.seriesVisible[s]);
        drawEnergyMainChart();
      });
    }
    var rbtns = document.querySelectorAll('.range-btn');
    for (var j=0;j<rbtns.length;j++) {
      rbtns[j].addEventListener('click', function() {
        state.energyRange = parseInt(this.getAttribute('data-range'),10);
        for (var k=0;k<rbtns.length;k++) rbtns[k].classList.remove('active');
        this.classList.add('active');
        var lbl = $('energyRangeLabel');
        if (lbl) lbl.textContent = 'окно: ' + this.textContent;
        drawEnergyMainChart();
      });
    }
    var canvas = $('energyMainChart');
    if (canvas) {
      canvas.addEventListener('mousemove', function(e) {
        var rect = canvas.getBoundingClientRect();
        var x = e.clientX - rect.left;
        var arr = getEnergySamples();
        if (arr.length < 2) return;
        var idx = Math.max(0, Math.min(arr.length-1, Math.round((x / rect.width) * (arr.length-1))));
        var p = arr[idx];
        var tt = $('energyTooltip');
        if (!tt) return;
        var rate = currentRate();
        tt.innerHTML =
          '<div style="font-weight:700;margin-bottom:4px">'+new Date(p.t).toLocaleTimeString('ru-RU')+'</div>' +
          '<div class="tt-row"><span>CPU</span><b>'+p.cpuW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row"><span>GPU</span><b>'+p.gpuW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row"><span>Память+Диски+Плата</span><b>'+p.otherDcW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row"><span>Потери БП</span><b>'+p.psuLossW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row"><span>Монитор/периферия</span><b>'+p.extW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row" style="border-top:1px solid #333;margin-top:4px;padding-top:4px"><span>Всего AC</span><b style="color:var(--amber)">'+p.acW.toFixed(1)+' Вт</b></div>' +
          '<div class="tt-row"><span>Стоимость</span><b style="color:var(--green)">'+(p.acW/1000*rate).toFixed(2)+' ₽/ч</b></div>';
        tt.style.display = 'block';
        tt.style.left = Math.min(rect.width - 210, x + 12) + 'px';
        tt.style.top = '10px';
      });
      canvas.addEventListener('mouseleave', function() {
        var tt = $('energyTooltip'); if (tt) tt.style.display = 'none';
      });
    }
  }

  function getEnergySamples() {
    var n = state.energyRange;
    var arr = state.live.slice(-n);
    if (arr.length >= 10) return arr;
    // если истории ещё мало — генерируем 60 точек вокруг текущего значения
    var out = [], now = Date.now();
    var dc = totalDcW(), acSys = acSystemW(), loss = psuLossW(), ac = totalAcW();
    var other = HW.ram.watts + allDisksW() + HW.eth.watts + settings.boardWatts;
    for (var i=0;i<60;i++) {
      var w = 0.94 + Math.sin(i/5)*0.04 + (i/60)*0.06;
      out.push({
        t: now - (60-i)*1000,
        cpuW: HW.cpu.watts * w,
        gpuW: HW.gpu.watts * w,
        otherDcW: other * w,
        psuLossW: (HW.cpu.watts*w + HW.gpu.watts*w + other*w) * (1/settings.psuEff - 1),
        extW: settings.extWatts,
        acW: (HW.cpu.watts*w + HW.gpu.watts*w + other*w)/settings.psuEff + settings.extWatts
      });
    }
    return out;
  }

  function drawEnergyMainChart() {
    var c = $('energyMainChart'); if (!c) return;
    var rect = c.getBoundingClientRect(); if (rect.width < 40) return;
    var W = Math.floor(rect.width), H = Math.floor(rect.height);
    c.width = W; c.height = H;
    var ctx = c.getContext('2d'); ctx.clearRect(0,0,W,H);

    var arr = getEnergySamples();
    // downsample до ~180 точек для плавности
    var step = Math.max(1, Math.floor(arr.length / 180));
    var pts = [];
    for (var i=0;i<arr.length;i+=step) pts.push(arr[i]);
    if (pts[pts.length-1] !== arr[arr.length-1]) pts.push(arr[arr.length-1]);

    var maxV = 350;
    for (var m=0;m<pts.length;m++) if (pts[m].acW > maxV) maxV = pts[m].acW;
    maxV *= 1.18;

    // Сетка
    ctx.strokeStyle = '#222228'; ctx.lineWidth = 1;
    for (var gx=1;gx<8;gx++){var x=W/8*gx;ctx.beginPath();ctx.moveTo(x,0);ctx.lineTo(x,H);ctx.stroke();}
    for (var gy=1;gy<4;gy++){var y=H/4*gy;ctx.beginPath();ctx.moveTo(0,y);ctx.lineTo(W,y);ctx.stroke();}

    var X = function(idx){ return (idx/(pts.length-1))*W; };
    var Y = function(v){ return H - (v/maxV)*(H-18) - 8; };

    // Слои стека
    var layers = [
      { key:'cpu', val:function(p){return p.cpuW;}, color:'rgba(56,189,248,0.55)', stroke:'#38bdf8' },
      { key:'gpu', val:function(p){return p.gpuW;}, color:'rgba(244,63,94,0.55)', stroke:'#f43f5e' },
      { key:'other', val:function(p){return p.otherDcW;}, color:'rgba(129,140,248,0.5)', stroke:'#818cf8' },
      { key:'psuLoss', val:function(p){return p.psuLossW;}, color:'rgba(251,146,60,0.65)', stroke:'#fb923c' },
      { key:'ext', val:function(p){return p.extW;}, color:'rgba(251,191,36,0.35)', stroke:'#fbbf24' }
    ];

    var cum = new Array(pts.length).fill(0);
    for (var l=0;l<layers.length;l++) {
      var layer = layers[l];
      if (!state.seriesVisible[layer.key]) continue;
      ctx.beginPath();
      for (var i2=0;i2<pts.length;i2++) {
        var yPrev = Y(cum[i2]);
        if (i2===0) ctx.moveTo(X(i2), yPrev); else ctx.lineTo(X(i2), yPrev);
      }
      for (var i3=pts.length-1;i3>=0;i3--) {
        var val = layer.val(pts[i3]);
        var yTop = Y(cum[i3] + val);
        ctx.lineTo(X(i3), yTop);
      }
      ctx.closePath();
      ctx.fillStyle = layer.color;
      ctx.fill();

      // контур сверху слоя
      ctx.beginPath();
      for (var i4=0;i4<pts.length;i4++) {
        var yS = Y(cum[i4] + layer.val(pts[i4]));
        if (i4===0) ctx.moveTo(X(i4), yS); else ctx.lineTo(X(i4), yS);
      }
      ctx.strokeStyle = layer.stroke;
      ctx.lineWidth = 1.2;
      ctx.stroke();

      for (var i5=0;i5<pts.length;i5++) cum[i5] += layer.val(pts[i5]);
    }

    // Линия AC Total
    if (state.seriesVisible.ac) {
      ctx.beginPath();
      for (var i6=0;i6<pts.length;i6++) {
        var yAc = Y(pts[i6].acW);
        if (i6===0) ctx.moveTo(X(i6), yAc); else ctx.lineTo(X(i6), yAc);
      }
      ctx.strokeStyle = '#4ade80';
      ctx.lineWidth = 2.4;
      ctx.stroke();
    }

    // Подписи шкалы Y
    ctx.fillStyle = '#6b6b74'; ctx.font = '10px Segoe UI';
    for (var s=0;s<=4;s++) {
      var valS = Math.round(maxV/4*s);
      ctx.fillText(valS + ' Вт', 6, H - 6 - (s/4)*(H-18));
    }
  }

  function updateEnergyTable() {
    var tb = $('energyTableBody'); if (!tb) return;
    var dc = totalDcW(), rate = currentRate();
    var rows = [
      { name:'CPU · '+HW.cpu.name, src:HW.cpu.source, w:HW.cpu.watts },
      { name:'GPU 0 · '+HW.gpu.name, src:HW.gpu.source, w:HW.gpu.watts },
      { name:'Память · '+HW.ram.name, src:'модель DDR4', w:HW.ram.watts }
    ];
    for (var d=0;d<HW.disks.length;d++) rows.push({ name:HW.disks[d].title+' · '+HW.disks[d].name, src:HW.disks[d].type+' ('+HW.disks[d].load+'%)', w:diskW(HW.disks[d]) });
    rows.push({ name:'Ethernet · '+HW.eth.name, src:'сеть', w:HW.eth.watts });
    rows.push({ name:'Плата / VRM / вентиляторы', src:'модель', w:settings.boardWatts });
    var html = '';
    for (var r=0;r<rows.length;r++) {
      var acRow = rows[r].w / settings.psuEff;
      html += '<tr><td>'+rows[r].name+'</td><td style="color:var(--muted)">'+rows[r].src+'</td>' +
        '<td class="num">'+rows[r].w.toFixed(1)+'</td><td class="num">'+acRow.toFixed(1)+'</td>' +
        '<td class="num green">'+(acRow/1000*rate).toFixed(2)+'</td><td class="num">'+(rows[r].w/dc*100).toFixed(1)+'%</td></tr>';
    }
    var acSys = acSystemW(), loss = psuLossW(), acTotal = totalAcW();
    html += '<tr class="total-row"><td>Итого системный блок (DC)</td><td style="color:var(--muted)">датчики + модель</td>' +
      '<td class="num">'+dc.toFixed(1)+'</td><td class="num">'+acSys.toFixed(1)+'</td>' +
      '<td class="num green">'+(acSys/1000*rate).toFixed(2)+'</td><td class="num">100%</td></tr>';
    html += '<tr><td>Потери БП на преобразование (AC−DC)</td><td style="color:var(--muted)">нагрев БП</td>' +
      '<td class="num">—</td><td class="num" style="color:var(--orange)">'+loss.toFixed(1)+'</td>' +
      '<td class="num" style="color:var(--orange)">'+(loss/1000*rate).toFixed(2)+'</td><td class="num">—</td></tr>';
    html += '<tr><td>Монитор и периферия (AC)</td><td style="color:var(--muted)">вне датчиков</td>' +
      '<td class="num">—</td><td class="num">'+settings.extWatts.toFixed(1)+'</td>' +
      '<td class="num green">'+(settings.extWatts/1000*rate).toFixed(2)+'</td><td class="num">—</td></tr>';
    html += '<tr class="grand-row"><td>Всего из розетки (AC)</td><td style="color:var(--muted)">БП + периферия</td>' +
      '<td class="num">—</td><td class="num amber">'+acTotal.toFixed(1)+'</td>' +
      '<td class="num green">'+(acTotal/1000*rate).toFixed(2)+'</td><td class="num">—</td></tr>';
    tb.innerHTML = html;
  }

  // ====== ИСТОРИЯ / КОМПОНЕНТЫ / НАСТРОЙКИ ======
  function renderHistory() {
    var rate = currentRate();
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">История</div></div>' +
      '<div class="device-name">Тариф '+rate.toFixed(2)+' ₽/кВт·ч · данные из SQLite через WS</div></div>' +
      '<div class="stats-grid" style="grid-template-columns:repeat(3,1fr);">' +
        '<div class="stat-cell"><div class="s-label">Предыдущий день</div><div class="s-val cyan">0.00 кВт·ч</div><div class="s-sub">накопится после первых суток работы</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий месяц</div><div class="s-val cyan">0.0 кВт·ч</div><div class="s-sub">накопится автоматически</div></div>' +
        '<div class="stat-cell"><div class="s-label">Предыдущий год</div><div class="s-val cyan">0 кВт·ч</div><div class="s-sub">накопится автоматически</div></div>' +
      '</div>' +
      '<div class="chart-box" style="margin-top:12px;"><div class="chart-head"><span>Потребление</span><b>—</b></div>' +
      '<div style="padding:30px;text-align:center;color:var(--muted);font-size:13px">История появится после накопления данных в SQLite (или включите демо-режим в настройках)</div></div>';
  }

  function renderComponents() {
    var rate = currentRate();
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">Компоненты и датчики</div></div><div class="device-name">WattLedger v1.0</div></div>' +
      '<table class="argus-table"><thead><tr><th>Устройство</th><th>Интерфейс</th><th class="num">DC, Вт</th><th class="num">AC, Вт</th><th class="num">₽/ч</th></tr></thead><tbody>' +
      '<tr><td>'+HW.cpu.name+'</td><td>'+HW.cpu.source+'</td><td class="num">'+HW.cpu.watts.toFixed(1)+'</td><td class="num">'+(HW.cpu.watts/settings.psuEff).toFixed(1)+'</td><td class="num green">'+(HW.cpu.watts/settings.psuEff/1000*rate).toFixed(2)+'</td></tr>' +
      '<tr><td>'+HW.gpu.name+'</td><td>'+HW.gpu.source+'</td><td class="num">'+HW.gpu.watts.toFixed(1)+'</td><td class="num">'+(HW.gpu.watts/settings.psuEff).toFixed(1)+'</td><td class="num green">'+(HW.gpu.watts/settings.psuEff/1000*rate).toFixed(2)+'</td></tr>' +
      '<tr><td>'+HW.ram.name+'</td><td>модель DDR4</td><td class="num">'+HW.ram.watts.toFixed(1)+'</td><td class="num">'+(HW.ram.watts/settings.psuEff).toFixed(1)+'</td><td class="num green">'+(HW.ram.watts/settings.psuEff/1000*rate).toFixed(2)+'</td></tr>' +
      '<tr><td>Блок питания</td><td>'+settings.psuModel+' (КПД '+Math.round(settings.psuEff*100)+'%)</td><td class="num">—</td><td class="num">'+acSystemW().toFixed(1)+'</td><td class="num green">'+(acSystemW()/1000*rate).toFixed(2)+'</td></tr>' +
      '<tr><td>Потери БП</td><td>нагрев</td><td class="num">—</td><td class="num" style="color:var(--orange)">'+psuLossW().toFixed(1)+'</td><td class="num" style="color:var(--orange)">'+(psuLossW()/1000*rate).toFixed(2)+'</td></tr>' +
      '<tr><td>Монитор и периферия</td><td>вне датчиков ПК</td><td class="num">—</td><td class="num">'+settings.extWatts.toFixed(1)+'</td><td class="num green">'+(settings.extWatts/1000*rate).toFixed(2)+'</td></tr>' +
      '</tbody></table>';
  }

  function renderSettings() {
    $('main').innerHTML =
      '<div class="main-header"><div class="main-title-row"><div class="main-title">Параметры</div></div><div class="device-name">Тариф, БП, периферия</div></div>' +
      '<div class="settings-grid">' +
        '<div class="field-box"><label>Тариф, ₽ / кВт·ч</label><input type="number" id="setTariff" value="'+settings.tariff+'" step="0.01"></div>' +
        '<div class="field-box"><label>Модель БП</label><input type="text" id="setPsuModel" value="'+settings.psuModel+'"></div>' +
        '<div class="field-box"><label>Мощность БП, Вт</label><input type="number" id="setPsuCap" value="'+settings.psuCapacity+'" step="10"></div>' +
        '<div class="field-box"><label>КПД БП (DC → AC)</label><select id="setEff">' +
          '<option value="0.82"'+(settings.psuEff==0.82?' selected':'')+'>80+ White (~82%)</option>' +
          '<option value="0.85"'+(settings.psuEff==0.85?' selected':'')+'>80+ Bronze (~85%)</option>' +
          '<option value="0.90"'+(settings.psuEff==0.90?' selected':'')+'>80+ Gold (~90%)</option>' +
          '<option value="0.92"'+(settings.psuEff==0.92?' selected':'')+'>80+ Platinum (~92%)</option>' +
          '<option value="0.94"'+(settings.psuEff==0.94?' selected':'')+'>80+ Titanium (~94%)</option>' +
        '</select></div>' +
        '<div class="field-box"><label>Плата / VRM / вентиляторы (DC, Вт)</label><input type="number" id="setBoard" value="'+settings.boardWatts+'" step="1"></div>' +
        '<div class="field-box"><label>Монитор + периферия (AC, Вт)</label><input type="number" id="setExt" value="'+settings.extWatts+'" step="1"></div>' +
        '<div class="field-box" style="grid-column:1/-1;"><label>WebSocket службы</label><input type="text" id="setWs" value="'+settings.wsUrl+'"></div>' +
      '</div>' +
      '<div style="margin-top:12px;display:flex;gap:8px;">' +
        '<button class="pill-btn" id="btnSaveSettings">💾 Сохранить</button>' +
        '<button class="pill-btn" id="btnReconnect">🔌 Переподключить WS</button>' +
      '</div>';
    $('btnSaveSettings').addEventListener('click', function() {
      settings.tariff = parseFloat($('setTariff').value) || 5;
      settings.psuModel = $('setPsuModel').value || 'БП';
      settings.psuCapacity = parseFloat($('setPsuCap').value) || 750;
      settings.psuEff = parseFloat($('setEff').value) || 0.9;
      settings.boardWatts = parseFloat($('setBoard').value) || 35;
      settings.extWatts = parseFloat($('setExt').value) || 45;
      settings.wsUrl = $('setWs').value;
      if (state.ws && state.ws.readyState === 1) state.ws.send(JSON.stringify({cmd:'set_config', config:settings}));
      renderSidebar(); renderMain();
    });
    $('btnReconnect').addEventListener('click', connectWS);
  }

  function drawGpuCharts() {
    var hist = state.live; if (hist.length < 2) return;
    var g = HW.gpu;
    drawChart('g3d', hist.map(function(_,i){return g.engine3d+Math.sin(i/3)*6;}), '#f43f5e', {maxV:100,minV:0});
    drawChart('gcopy', hist.map(function(){return g.engineCopy;}), '#f43f5e', {maxV:100,minV:0});
    drawChart('gcomp', hist.map(function(_,i){return g.engineCompute+Math.cos(i/4)*6;}), '#f43f5e', {maxV:100,minV:0});
    drawChart('gvram1', hist.map(function(){return 15.1;}), '#f43f5e', {maxV:16,minV:0,rows:2});
    drawChart('gvram2', hist.map(function(){return 1.1;}), '#f43f5e', {maxV:16,minV:0,rows:2});
    drawChart('gpuWattChart', hist.map(function(p){return p.gpuW;}), '#fbbf24', {maxV:220,minV:0});
  }

  function updateLiveNumbers() {
    var rate = currentRate(), dc = totalDcW(), acSys = acSystemW(), loss = psuLossW(), ac = totalAcW();

    if ($('ehAcW')) $('ehAcW').textContent = ac.toFixed(1);
    if ($('ehRubH')) $('ehRubH').textContent = (ac/1000*rate).toFixed(2);
    if ($('ehPsuLossW')) $('ehPsuLossW').textContent = loss.toFixed(1);
    if ($('ehPsuLossRub')) $('ehPsuLossRub').textContent = (loss/1000*rate).toFixed(2);
    if ($('ehTodayKwh')) $('ehTodayKwh').textContent = state.todayKwh.toFixed(3);
    if ($('ehTodayRub')) $('ehTodayRub').textContent = (state.todayKwh*rate).toFixed(2);

    if ($('psuLoadVal')) $('psuLoadVal').textContent = dc.toFixed(1)+' Вт ('+((dc/settings.psuCapacity)*100).toFixed(1)+'%)';
    if ($('psuAcVal')) $('psuAcVal').textContent = acSys.toFixed(1)+' Вт';
    if ($('psuLossVal')) $('psuLossVal').textContent = loss.toFixed(1)+' Вт';
    if ($('psuLossRub')) $('psuLossRub').textContent = '≈ '+(loss/1000*rate).toFixed(2)+' ₽/ч · '+(loss/1000*rate*24*365).toFixed(0)+' ₽/год (24/7)';
    if ($('psuExtVal')) $('psuExtVal').textContent = settings.extWatts.toFixed(1)+' Вт';
    if ($('psuBarDc')) $('psuBarDc').style.width = Math.min(100, (dc/settings.psuCapacity)*100)+'%';
    if ($('psuBarLoss')) $('psuBarLoss').style.width = Math.min(100, (loss/settings.psuCapacity)*100)+'%';
    if ($('psuModelLabel')) $('psuModelLabel').textContent = settings.psuModel+' · КПД '+Math.round(settings.psuEff*100)+'% · макс. '+settings.psuCapacity+' Вт';

    // Виджет
    if ($('dwAc')) {
      $('dwAc').textContent = ac.toFixed(0);
      $('dwRubH').textContent = (ac/1000*rate).toFixed(2);
      $('dwTariff').textContent = rate.toFixed(2);
      $('dwBreakdown').textContent = 'БП: '+acSys.toFixed(0)+' Вт · Потери БП: '+loss.toFixed(0)+' Вт · Периферия: '+settings.extWatts+' Вт';
      $('dwTodayKwh').textContent = state.todayKwh.toFixed(3);
      $('dwTodayRub').textContent = (state.todayKwh*rate).toFixed(2);
    }

    // Мини-спарклайн виджета
    var c = $('dwSpark');
    if (c) {
      var ctx=c.getContext('2d'), W=c.width, H=c.height; ctx.clearRect(0,0,W,H);
      var vals = state.live.slice(-30).map(function(p){return p.acW;});
      if (vals.length>1) {
        var maxV = Math.max.apply(null, vals.concat([100]))*1.15;
        ctx.beginPath();
        for (var v=0;v<vals.length;v++) {
          var x=(v/(vals.length-1))*W, y=H-(vals[v]/maxV)*(H-6)-3;
          if(v===0)ctx.moveTo(x,y);else ctx.lineTo(x,y);
        }
        ctx.strokeStyle='#fbbf24'; ctx.lineWidth=1.8; ctx.stroke();
        ctx.lineTo(W,H);ctx.lineTo(0,H);ctx.closePath();
        var g=ctx.createLinearGradient(0,0,0,H);
        g.addColorStop(0,'rgba(251,191,36,0.4)'); g.addColorStop(1,'rgba(251,191,36,0.02)');
        ctx.fillStyle=g; ctx.fill();
      }
    }

    updateSidebarTexts();
    if (state.view === 'energy') {
      updateEnergyTable();
      drawEnergyMainChart();
    }
    if (state.view === 'gpu') drawGpuCharts();
  }

  function tick() {
    var now = performance.now();
    var dt = (now - state.lastTick)/1000;
    if (dt <= 0 || dt > 10) dt = 1;
    state.lastTick = now;

    if (!state.wsConnected) {
      HW.cpu.watts = Math.round(Math.max(55, Math.min(125, 95+(Math.random()-0.5)*10)));
      HW.cpu.freq = +(4.43+(Math.random()-0.5)*0.1).toFixed(2);
      HW.cpu.load = Math.round(Math.max(25, Math.min(95, 61+(Math.random()-0.5)*10)));
      HW.gpu.watts = Math.round(Math.max(75, Math.min(155, 128+(Math.random()-0.5)*10)));
      HW.gpu.temp = Math.round(52+(Math.random()-0.5)*3);
      HW.gpu.load = Math.round(Math.max(60, Math.min(98, 91+(Math.random()-0.5)*5)));
    }

    var dc = totalDcW(), acSys = acSystemW(), loss = psuLossW(), ac = totalAcW();
    state.todayKwh += (ac * dt) / 3600000;

    var otherDc = HW.ram.watts + allDisksW() + HW.eth.watts + settings.boardWatts;
    state.live.push({
      t: now, cpuW: HW.cpu.watts, gpuW: HW.gpu.watts, otherDcW: otherDc,
      psuLossW: loss, extW: settings.extWatts, acW: ac
    });
    if (state.live.length > 3600) state.live.shift();

    updateLiveNumbers();
    drawMiniSparks();
  }

  function connectWS() {
    var url = settings.wsUrl;
    if (!url) return;
    try {
      var ws = new WebSocket(url);
      ws.onopen = function() {
        state.ws = ws; state.wsConnected = true;
        if ($('wsStatus')) $('wsStatus').innerHTML = '<span class="dot-green"></span> служба подключена (WS)';
        if ($('srcBadge')) $('srcBadge').textContent = 'источник: служба WattLedger (WS)';
        ws.send(JSON.stringify({cmd:'history'}));
        ws.send(JSON.stringify({cmd:'get_config'}));
      };
      ws.onmessage = function(ev) {
        try {
          var d = JSON.parse(ev.data);
          if (d.cpu) {
            if (typeof d.cpu.package_w === 'number') HW.cpu.watts = Math.round(d.cpu.package_w);
            if (typeof d.cpu.load_pct === 'number') HW.cpu.load = Math.round(d.cpu.load_pct);
            if (typeof d.cpu.freq_ghz === 'number') HW.cpu.freq = d.cpu.freq_ghz;
            if (typeof d.cpu.temp_c === 'number') HW.cpu.temp = d.cpu.temp_c;
            if (d.cpu.source) HW.cpu.source = d.cpu.source;
          }
          var g = Array.isArray(d.gpu) ? d.gpu[0] : d.gpu;
          if (g) {
            if (typeof g.board_w === 'number') HW.gpu.watts = Math.round(g.board_w);
            if (typeof g.temp_c === 'number') HW.gpu.temp = g.temp_c;
            if (typeof g.load_pct === 'number') HW.gpu.load = Math.round(g.load_pct);
            if (g.source) HW.gpu.source = g.source;
          }
          if (typeof d.psu_eff === 'number') settings.psuEff = d.psu_eff;
          if (typeof d.ext_w === 'number') settings.extWatts = d.ext_w;
          if (typeof d.board_w === 'number') settings.boardWatts = d.board_w;
        } catch(e) {}
      };
      ws.onclose = function() {
        state.wsConnected = false; state.ws = null;
        if ($('wsStatus')) $('wsStatus').innerHTML = '<span class="dot-amber"></span> демо-режим (служба не найдена)';
        setTimeout(connectWS, 3000);
      };
      ws.onerror = function() { state.wsConnected = false; };
    } catch(e) { state.wsConnected = false; setTimeout(connectWS, 3000); }
  }

  function syncToolbar() {
    var btns = document.querySelectorAll('.toolbar-left .icon-btn');
    for (var i=0;i<btns.length;i++) btns[i].classList.toggle('active', btns[i].getAttribute('data-view')===state.view);
  }

  function init() {
    for (var i=0;i<60;i++) {
      var ac = 360+(Math.random()-0.5)*15;
      var cpu = 95+(Math.random()-0.5)*8;
      var gpu = 128+(Math.random()-0.5)*10;
      var other = 55;
      var dc = cpu+gpu+other;
      state.live.push({
        t: performance.now()-i*1000,
        cpuW: cpu, gpuW: gpu, otherDcW: other,
        psuLossW: dc*(1/settings.psuEff - 1),
        extW: settings.extWatts, acW: ac
      });
    }

    if (!isWidgetMode) {
      var tbtns = document.querySelectorAll('.toolbar-left .icon-btn');
      for (var j=0;j<tbtns.length;j++) {
        tbtns[j].addEventListener('click', function() {
          state.view = this.getAttribute('data-view');
          state.selected = (state.view==='energy') ? 'energy' : state.view;
          syncToolbar(); renderSidebar(); renderMain();
        });
      }
      $('btnToggleWidget').addEventListener('click', function() {
        $('desktopWidget').classList.toggle('hidden');
        this.classList.toggle('active', !$('desktopWidget').classList.contains('hidden'));
      });
      $('btnWidgetTop').addEventListener('click', function() { $('btnToggleWidget').click(); });
      $('btnTrayTop').addEventListener('click', function() {
        var st=$('wsStatus'); if (st) st.innerHTML = '<span class="dot-amber"></span> трей: Открыть / Виджет / Выход — меню по клику по иконке в трее';
      });
      $('btnSnapshot').addEventListener('click', function() { tick(); });

      renderSidebar(); renderMain();
    } else {
      $('dwOpenMain').addEventListener('click', function() {
        if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage('show-main');
      });
      $('dwHide').addEventListener('click', function() {
        if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage('hide-widget');
      });
    }

    connectWS();
    updateLiveNumbers();
    setInterval(tick, 1000);
    window.addEventListener('resize', function() {
      if (state.view === 'energy') drawEnergyMainChart();
      if (state.view === 'gpu') drawGpuCharts();
    });
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
