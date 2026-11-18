const tr = chrome.i18n.getUILanguage().startsWith("tr");
const copy = (en, turkish) => tr ? turkish : en;
const statusText = document.getElementById("status");
const code = document.getElementById("code");
const toggle = document.getElementById("toggle");
let tabId;
let connected = false;
document.documentElement.lang = tr ? "tr" : "en";
code.setAttribute("aria-label", copy("Tab code", "Sekme kodu"));
code.addEventListener("focus", () => code.select());
function show(tab) {
  connected = Boolean(tab);
  code.hidden = !connected;
  code.value = tab || "";
  statusText.textContent = connected
    ? copy("Paste this tab code into your AI Bridge chat.", "Bu sekme kodunu AI Bridge sohbetine yapıştır.")
    : copy("Allow AI Bridge to fill fields and click buttons on this page.", "AI Bridge bu sayfadaki alanları doldurabilir ve düğmelere basabilir.");
  toggle.textContent = connected ? copy("Disconnect", "Bağlantıyı kes") : copy("Connect this tab", "Bu sekmeyi bağla");
  toggle.disabled = false;
}
async function send(action) {
  const response = await chrome.runtime.sendMessage({action, tabId});
  if (response.error) throw Error(response.error);
  show(response.tab);
}
toggle.onclick = async () => {
  toggle.disabled = true;
  try { await send(connected ? "disconnect" : "connect"); }
  catch (e) {
    statusText.textContent = copy("Check the host registration and page permissions. ", "Köprü kaydını ve sayfa iznini kontrol et. ") + e.message;
    toggle.disabled = false;
  }
};
(async () => {
  try {
    const [tab] = await chrome.tabs.query({active: true, currentWindow: true});
    if (!tab?.id || !/^https?:\/\//.test(tab.url || "")) {
      statusText.textContent = copy("Open this extension on a web page.", "Uzantıyı bir web sayfasında aç.");
      return;
    }
    tabId = tab.id;
    await send("status");
  } catch (e) { statusText.textContent = e.message; }
})();
