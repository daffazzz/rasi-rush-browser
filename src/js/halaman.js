// Berjalan di semua dokumen: halaman rasi://, halaman ekstensi, dan unduhan dari halaman web.
(function () {
  const BR = @JEMBATAN@;
  const proto = location.protocol;
  if (proto === 'rasi:') { const b = BR('@INTERN@'); b.H.def(window, 'rasi', (op, v) => JSON.parse(b.raw('int:' + op, JSON.stringify(v === undefined ? null : v)))); return; }
  if (proto === 'chrome-extension:') {
    const b = BR('@HALAMAN@'), RT = @RUNTIME@; const id = location.host, G = window, def = b.H.def;
    if (!b.boot(RT, id, 'page')) return;
    def(G, 'browser', G.chrome);
    def(G, 'close', () => { b.raw('ui', '{"op":"tutup"}'); });
    if (location.pathname === '/_generated_background_page.html') { // lingkungan service worker
      const ambil = (u) => { const x = new XMLHttpRequest(); x.open('GET', new URL(u, location.href).href, false); x.send(); if (x.status && x.status >= 400) throw new Error('Gagal memuat ' + u); return x.responseText; };
      def(G, 'importScripts', (...l) => { for (const u of l) (0, eval)(ambil(u) + '\n//# sourceURL=' + new URL(u, location.href).href); });
      def(G, 'clients', { matchAll: () => Promise.resolve([]), claim: () => Promise.resolve(), openWindow: (u) => G.chrome.tabs.create({ url: u }), get: () => Promise.resolve(undefined) });
      def(G, 'registration', { scope: location.origin + '/', active: { state: 'activated' }, showNotification: (t, o) => G.chrome.runtime && (b.raw('ui', JSON.stringify({ op: 'notify', title: t, text: o && o.body || '' })), Promise.resolve()), update: () => Promise.resolve() });
      def(G, 'skipWaiting', () => Promise.resolve());
      b.later(() => { for (const t of ['install', 'activate']) { const e = new Event(t); e.waitUntil = () => {}; G.dispatchEvent(e); } }, 0);
    }
    return;
  }
  if (proto !== 'http:' && proto !== 'https:' && proto !== 'file:') return;
  // YouTube: tampilkan hanya API yang sudah terbukti jalan dengan pemutarnya di Servo.
  if (/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) { for (const [o, l] of [[window, ['indexedDB', 'OffscreenCanvas', 'OffscreenCanvasRenderingContext2D', 'Notification']], [Navigator.prototype, ['permissions', 'storage']]]) for (const k of l) try { if (!delete o[k] || k in o) Object.defineProperty(o, k, { value: undefined, configurable: true, writable: true }); } catch (_) {} }
  // Servo belum mengenal unduhan: <a download> dan blob: diserahkan ke Rasi.
  const b = BR('@WEB@'), A = HTMLAnchorElement.prototype, click = A.click, disp = EventTarget.prototype.dispatchEvent, f = window.fetch.bind(window), chr = String.fromCharCode, b64 = window.btoa.bind(window);
  if (!('download' in A)) Object.defineProperty(A, 'download', { get() { return this.getAttribute('download') || ''; }, set(v) { this.setAttribute('download', v); }, configurable: true, enumerable: true });
  const simpan = (a) => {
    const u = a.href, n = a.getAttribute('download') || ''; if (!u) return false;
    if (/^(blob|data):/.test(u)) { f(u).then((r) => r.arrayBuffer()).then((buf) => { const d = new Uint8Array(buf), Z = 6291456; for (let i = 0; i === 0 || i < d.length; i += Z) { const p = d.subarray(i, i + Z); let s = ''; for (let k = 0; k < p.length; k += 32768) s += chr.apply(null, p.subarray(k, k + 32768)); b.raw('simpan', JSON.stringify({ n, d: b64(s), mulai: i === 0, akhir: i + Z >= d.length })); } }).catch((e) => b.H.report(e)); return true; }
    if (/^https?:/.test(u) && new URL(u).origin === location.origin) { b.raw('unduh', JSON.stringify({ u, n })); return true; } return false;
  };
  b.on('click', (e) => { if (e.defaultPrevented || e.button) return; for (const x of e.composedPath()) if (x.localName === 'a' && x.hasAttribute('download')) { if (simpan(x)) e.preventDefault(); return; } });
  A.click = function () { if (!this.isConnected && this.hasAttribute('download') && simpan(this)) return; return click.call(this); };
  A.dispatchEvent = function (e) { if (e && e.type === 'click' && !this.isConnected && this.hasAttribute('download') && simpan(this)) return true; return disp.call(this, e); };
})();
