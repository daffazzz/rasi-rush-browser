// Skrip konten satu ekstensi. Dibuat ulang oleh Rasi setiap kali daftar skripnya berubah.
(function () {
  if (!/^(https?|file):$/.test(location.protocol)) return;
  const U = location.href, cocok = (p) => {
    if (p === '<all_urls>') return true; const m = /^(\*|https?|file|ftp):\/\/([^/]*)(\/.*)$/.exec(p); if (!m) return false; const l = location, h = m[2];
    if (m[1] === '*' ? !/^https?:$/.test(l.protocol) : l.protocol !== m[1] + ':') return false;
    if (h !== '*' && l.protocol !== 'file:') { if (h.startsWith('*.')) { const d = h.slice(2); if (l.hostname !== d && !l.hostname.endsWith('.' + d)) return false; } else if (h !== l.hostname && h !== l.host) return false; }
    return new RegExp('^' + m[3].replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*') + '$').test(l.pathname + l.search);
  }, TOP = window === window.top;
  const L = [@DAFTAR@].filter((s) => (s.semua || TOP) && s.m.some(cocok) && !s.x.some(cocok));
  if (!L.length && !(@SELALU@ && TOP)) return;
  const b = (@JEMBATAN@)('@TOKEN@'), RT = @RUNTIME@;
  const api = b.boot(RT, '@ID@', 'content', '@JALAN@'); if (!api) return;
  const css = L.map((s) => s.css).filter(Boolean).join('\n'); if (css) try { const s = new CSSStyleSheet(); s.replaceSync(css); document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; } catch (e) { b.H.report(e); }
  const go = (t) => { for (const s of L) if (s.at === t && s.f) try { s.main ? s.f.call(window) : s.f.call(window, api, api); } catch (e) { b.H.report(e); } };
  go(0); const siap = () => { go(1); b.later(() => go(2), 0); };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', siap, { once: true }); else siap();
})();
