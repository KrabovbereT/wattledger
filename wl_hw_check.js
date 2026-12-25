const ws = new WebSocket('ws://127.0.0.1:8765');
const t = setTimeout(() => { console.log('TIMEOUT'); process.exit(2); }, 15000);
ws.onmessage = (e) => {
  let d; try { d = JSON.parse(e.data); } catch { return; }
  if (!d.hardware) return;
  clearTimeout(t);
  const h = d.hardware;
  console.log('GPUS:', JSON.stringify(h.gpus, null, 1));
  console.log('NETS:', JSON.stringify(h.nets, null, 1));
  console.log('DISKS:', JSON.stringify((h.disks||[]).map(x => ({model:x.model, number:x.number, rotation:x.rotation}))));
  ws.close(); process.exit(0);
};