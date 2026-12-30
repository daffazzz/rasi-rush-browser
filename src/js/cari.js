(() => {
  const q = @KATA@.toLowerCase(), S = Symbol.for('rasi-cari'), s = getSelection(); if (!q) { s.removeAllRanges(); delete window[S]; return ''; }
  const w = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT), l = []; let n;
  while ((n = w.nextNode()) && l.length < 5000) { const p = n.parentElement; if (!p || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test(p.tagName)) continue; const t = n.data.toLowerCase(); let i = -1; while ((i = t.indexOf(q, i + 1)) >= 0) if (p.getClientRects().length) l.push([n, i]); }
  if (!l.length) { s.removeAllRanges(); return 'Tidak ada'; }
  const o = window[S], i = o && o.q === q ? (o.i + (@MUNDUR@ ? -1 : 1) + l.length) % l.length : 0; window[S] = { q, i }; const [t, k] = l[i]; s.setBaseAndExtent(t, k, t, k + q.length); t.parentElement.scrollIntoView({ block: 'center' }); return (i + 1) + '/' + l.length;
})()
