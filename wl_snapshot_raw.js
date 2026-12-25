const ws = new WebSocket('ws://127.0.0.1:8765');
const t = setTimeout(() => { console.log('TIMEOUT'); process.exit(2); }, 20000);
ws.onmessage = (e) => {
  let d; try { d = JSON.parse(e.data); } catch { return; }
  if (d.type !== 'snapshot' && !d.cpu) return;
  clearTimeout(t);
  console.log('KEYS:', Object.keys(d).join(', '));
  console.log('GPU:', JSON.stringify(d.gpu));
  console.log('DISKS:', JSON.stringify(d.disks));
  console.log('NIC:', JSON.stringify(d.nic));
  console.log('UPTIME KEYS:', JSON.stringify(Object.fromEntries(Object.entries(d).filter(([k]) => k.includes('uptime')))));
  ws.close(); process.exit(0);
};