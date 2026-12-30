chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: 'sorot', title: 'Sorot "%s"', contexts: ['selection'] });
});
chrome.contextMenus.onClicked.addListener((info) => {
  if (info.menuItemId === 'sorot') chrome.storage.sync.set({ kata: info.selectionText.trim() });
});
chrome.runtime.onMessage.addListener((pesan, pengirim) => {
  if (pesan.jenis !== 'jumlah' || !pengirim.tab) return;
  chrome.action.setBadgeBackgroundColor({ color: '#d9480f' });
  chrome.action.setBadgeText({ tabId: pengirim.tab.id, text: pesan.jumlah ? String(pesan.jumlah) : '' });
});
