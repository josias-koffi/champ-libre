// Serveur HTTP témoin (avec Range) pour comparer avec champ:// : node test/serveur-http.mjs [port]
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const racine = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'www');
const types = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mp4': 'video/mp4', '.webm': 'video/webm', '.json': 'application/json' };
http.createServer((req, res) => {
  if (req.method === 'POST' && req.url === '/__resultats') { // témoin : la page n'a pas d'IPC Tauri ici
    let c = ''; req.on('data', d => c += d).on('end', () => { fs.writeFileSync(process.env.E1_OUT || '/tmp/e1-http.json', c); res.writeHead(204).end(); console.log('résultats reçus'); });
    return;
  }
  const f = path.join(racine, path.normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname)));
  if (!f.startsWith(racine) || !fs.existsSync(f) || fs.statSync(f).isDirectory()) { res.writeHead(404).end(); return; }
  const n = fs.statSync(f).size, h = { 'Content-Type': types[path.extname(f)] || 'application/octet-stream', 'Accept-Ranges': 'bytes' };
  const m = /bytes=(\d*)-(\d*)/.exec(req.headers.range || '');
  if (!m) { res.writeHead(200, { ...h, 'Content-Length': n }); fs.createReadStream(f).pipe(res); return; }
  const d = m[1] === '' ? n - Number(m[2]) : Number(m[1]), e = m[1] !== '' && m[2] !== '' ? Math.min(Number(m[2]), n - 1) : n - 1;
  res.writeHead(206, { ...h, 'Content-Range': `bytes ${d}-${e}/${n}`, 'Content-Length': e - d + 1 });
  fs.createReadStream(f, { start: d, end: e }).pipe(res);
}).listen(Number(process.argv[2] || 8099), '127.0.0.1');
