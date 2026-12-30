const kata = document.querySelector('#kata'), info = document.querySelector('#info');
async function hitung() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  try { const n = await chrome.tabs.sendMessage(tab.id, { jenis: 'hitung' }); info.textContent = n + ' kata ditemukan di halaman ini.'; }
  catch { info.textContent = 'Halaman ini tidak bisa disorot.'; }
}
chrome.storage.sync.get({ kata: '' }).then((d) => { kata.value = d.kata; kata.focus(); hitung(); });
document.querySelector('form').addEventListener('submit', async (e) => {
  e.preventDefault(); await chrome.storage.sync.set({ kata: kata.value.trim() }); setTimeout(hitung, 150);
});
