const attached = new Map();

function disconnect(tabId, link) {
  if (attached.get(tabId) !== link) return;
  attached.delete(tabId);
  link.port.disconnect();
  chrome.action.setBadgeText({tabId, text: ""}).catch(() => {});
}

function origin(url) {
  try {
    const page = new URL(url);
    return ["http:", "https:"].includes(page.protocol) ? page.origin : null;
  } catch { return null; }
}

async function observeDocument(tabId, expectedOrigin) {
  if (!expectedOrigin || origin((await chrome.tabs.get(tabId)).url) !== expectedOrigin)
    throw Error("Tab left the connected site.");
  const [document] = await chrome.scripting.executeScript({
    target: {tabId, frameIds: [0]}, files: ["controls.js"]
  });
  if (!document?.documentId || document.result !== expectedOrigin) throw Error("Tab changed site.");
  return document.documentId;
}

async function connect(tabId) {
  if (attached.has(tabId)) throw Error("This tab is already connecting or connected.");
  const site = origin((await chrome.tabs.get(tabId)).url);
  await observeDocument(tabId, site);
  if (attached.has(tabId)) throw Error("This tab is already connected.");
  const port = chrome.runtime.connectNative("com.birkankader.ai_bridge_tab");
  const link = {port, site, documentId: null, tab: null};
  attached.set(tabId, link);
  return new Promise((resolve, reject) => {
    const expires = setTimeout(() => {
      reject(Error("The browser host did not respond."));
      disconnect(tabId, link);
    }, 5000);
    port.onDisconnect.addListener(() => {
      const reason = chrome.runtime.lastError?.message || "Tab disconnected.";
      clearTimeout(expires);
      reject(Error(reason));
      disconnect(tabId, link);
    });
    port.onMessage.addListener(async request => {
      if (attached.get(tabId) !== link) return;
      if (!link.tab) {
        if (!/^[0-9a-f]{12}$/.test(request?.tab || "")) return disconnect(tabId, link);
        clearTimeout(expires);
        link.tab = request.tab;
        chrome.action.setBadgeText({tabId, text: "ON"}).catch(() => {});
        resolve(link.tab);
        return;
      }
      if (!["list", "click", "fill"].includes(request?.action)) return disconnect(tabId, link);
      try {
        // Only a new observation can issue targets in a new document.
        if (request.action === "list") link.documentId = await observeDocument(tabId, link.site);
        if (attached.get(tabId) !== link) return;
        if (!link.documentId) {
          port.postMessage({error: "Document changed. List the tab controls again."});
          return;
        }
        const [reply] = await chrome.scripting.executeScript({
          target: {tabId, documentIds: [link.documentId]},
          func: command => {
            try { return {result: globalThis.aiBridgeTab(command)}; }
            catch (e) { return {error: e.message}; }
          },
          args: [request.action === "list" ? {...request, listId: crypto.randomUUID()} : request]
        });
        port.postMessage(reply.result);
      } catch {
        if (attached.get(tabId) !== link) return;
        const tab = await chrome.tabs.get(tabId).catch(() => null);
        if (origin(tab?.url) !== link.site) return disconnect(tabId, link);
        link.documentId = null;
        if (attached.get(tabId) === link)
          port.postMessage({error: "Document changed. Inspect the tab before repeating an action."});
      }
    });
  });
}

chrome.tabs.onUpdated.addListener((tabId, change, tab) => {
  const link = attached.get(tabId);
  if (link && (change.url || change.status === "complete") && origin(tab.url) !== link.site)
    disconnect(tabId, link);
});

function tabClosed(tabId) {
  const link = attached.get(tabId);
  if (link) disconnect(tabId, link);
}
chrome.tabs.onRemoved.addListener(tabClosed);
chrome.tabs.onReplaced.addListener((_added, removed) => tabClosed(removed));

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (message.action === "document_closed") {
    const tabId = sender.tab?.id;
    const link = attached.get(tabId);
    if (link && sender.documentId === link.documentId) link.documentId = null;
    return;
  }
  if (sender.url !== chrome.runtime.getURL("popup.html")) return;
  const {tabId, action} = message;
  const link = attached.get(tabId);
  if (action === "status") reply({tab: link?.tab || null});
  if (action === "disconnect") {
    if (link) disconnect(tabId, link);
    reply({tab: null});
  }
  if (action === "connect") {
    connect(tabId).then(tab => reply({tab}), e => reply({error: e.message}));
    return true;
  }
});
