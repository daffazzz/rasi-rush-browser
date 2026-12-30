// Menyorot semua kemunculan kata lalu melaporkan jumlahnya ke latar belakang.
function hapus() {
  for (const m of document.querySelectorAll('mark.sorot-kata')) { const p = m.parentNode; m.replaceWith(m.textContent); p.normalize(); }
}
function sorot(kata) {
  hapus();
  let jumlah = 0;
  if (kata) {
    const jalan = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), teks = [];
    while (jalan.nextNode()) if (!jalan.currentNode.parentElement.closest('script,style,textarea,mark')) teks.push(jalan.currentNode);
    const cari = kata.toLowerCase();
    for (let t of teks) {
      let i;
      while ((i = t.data.toLowerCase().indexOf(cari)) >= 0) {
        const kena = t.splitText(i); t = kena.splitText(kata.length);
        const m = document.createElement('mark'); m.className = 'sorot-kata'; kena.replaceWith(m); m.append(kena); jumlah++;
      }
    }
  }
  chrome.runtime.sendMessage({ jenis: 'jumlah', jumlah });
  return jumlah;
}
chrome.storage.sync.get({ kata: '' }).then(({ kata }) => sorot(kata));
chrome.storage.onChanged.addListener((ubah) => { if (ubah.kata) sorot(ubah.kata.newValue); });
chrome.runtime.onMessage.addListener((pesan, _, balas) => { if (pesan.jenis === 'hitung') balas(document.querySelectorAll('mark.sorot-kata').length); });
