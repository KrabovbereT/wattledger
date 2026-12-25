// Разовый WS-клиент: ждёт Snapshot и печатает ключевые поля v1.8.
const ws = new WebSocket('ws://127.0.0.1:8765');
let done = false;
const t = setTimeout(() => { if (!done) { console.log('TIMEOUT'); process.exit(2); } }, 20000);
ws.onmessage = (e) => {
  let d; try { d = JSON.parse(e.data); } catch { return; }
  if (d.type !== 'snapshot' && !d.cpu) return;
  done = true; clearTimeout(t);
  const out = {
    version: d.version,
    system_uptime_sec: d.system_uptime_sec,
    uptime_sec: d.uptime_sec,
    cpu: d.cpu,
    gpu: (d.gpu || []).map(g => ({
      name: g.name, source: g.source, load_pct: g.load_pct, temp_c: g.temp_c,
      board_w: g.board_w, engines_3d: g.engines_3d, engines_copy: g.engines_copy,
      engines_compute: g.engines_compute, vram_used_gb: g.vram_used_gb,
      vram_total_gb: g.vram_total_gb, vram_shared_used_gb: g.vram_shared_used_gb,
      vram_shared_total_gb: g.vram_shared_total_gb, sleeping: g.sleeping
    })),
    disks: d.disks,
    nic: d.nic,
    has_uptime_total: Object.keys(d).some(k => k.startsWith('uptime_total'))
  };
  console.log(JSON.stringify(out, null, 1));
  ws.close(); process.exit(0);
};
ws.onerror = (e) => { console.log('WS ERROR', e.message || ''); };