// Jembatan antara halaman dan Rasi. Semua fungsi bawaan diambil sebelum skrip halaman berjalan.
(function (TOKEN) {
  'use strict';
  const W = window, P = W.prompt.bind(W), J = JSON.parse, S = JSON.stringify, on = W.addEventListener.bind(W), later = W.setTimeout.bind(W), err = console.error.bind(console), TOP = W === W.top, SEP = '\u0001', DOC = String(performance.timeOrigin) + (TOP ? '' : Math.random());
  let ep = 0;
  const raw = (op, v) => { const r = P(SEP + 'rasi' + SEP + TOKEN + SEP + ep + SEP + op + SEP + v, ''); return r === null ? 'null' : r; };
  const H = { def: (o, k, v) => Object.defineProperty(o, k, { value: v, writable: true, configurable: true, enumerable: false }), report: (e) => err(e && e.stack ? String(e) + '\n' + e.stack : e), ext() {} };
  // buka satu titik pesan untuk ekstensi `id`
  const boot = (RT, id, kind, X) => {
    const b = J(raw('boot', S({ id, kind, doc: DOC, top: TOP, url: location.href }))); if (!b || !b.ep) return null; ep = b.ep;
    const api = RT({ ext: raw }, kind, S(b.info), H), pull = () => { for (const m of J(raw('pull', 'null')) || []) H.ext(m); };
    on('rasi-sinyal', pull); if (X) on('rasi-jalan-' + X, (e) => { e.stopImmediatePropagation(); const d = e.detail; H.jalan(d[0], d[1], d[2], d[3]); }, true);
    // sinyal hanya sampai ke dokumen utama; bingkai di dalamnya memeriksa sendiri
    if (!TOP) { const t = () => { if (ep) { pull(); later(t, H.sibuk() ? 40 : 900); } }; later(t, 40); }
    return api;
  };
  return { raw, H, boot, TOP, later, on };
})
