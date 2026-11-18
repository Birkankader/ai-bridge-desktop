// Runs once in the extension's isolated world in the top-level document.
(() => {
  if (globalThis.aiBridgeTab) return location.origin;
  let targets = new Map();
  let listedUrl;
  const selector = "input, textarea, select, button, [role=button]";
  function kind(el) {
    if (el instanceof HTMLInputElement) {
      if (["button", "reset", "submit"].includes(el.type)) return "button";
      if (["text", "search", "email", "url", "tel", "number"].includes(el.type)) return "field";
      return null;
    }
    if (el instanceof HTMLTextAreaElement) return "field";
    if (el instanceof HTMLSelectElement && !el.multiple) return "select";
    if (el instanceof HTMLButtonElement || el.matches("[role=button]")) return "button";
    return null;
  }
  function available(el) {
    const rect = el.getBoundingClientRect();
    return el.isConnected && rect.width > 0 && rect.height > 0 &&
      (el.checkVisibility?.({checkOpacity: true, checkVisibilityCSS: true}) ?? true) &&
      getComputedStyle(el).visibility === "visible" &&
      !el.closest('[inert],[hidden],[aria-hidden="true"],[aria-disabled="true"]') &&
      !el.matches(":disabled");
  }
  function label(el, role) {
    const labelledBy = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean)
      .map(id => document.getElementById(id)?.textContent || "").join(" ").trim();
    const labels = Array.from(el.labels || [], item => item.innerText).join(" ").trim();
    return (labelledBy || el.getAttribute("aria-label") || labels ||
      (role === "button" && (el.innerText || el.getAttribute("value"))) ||
      el.getAttribute("placeholder") || el.title || el.name || el.id || "").trim().slice(0, 180);
  }
  function identity(el, role) {
    return JSON.stringify([role, label(el, role), el.id, el.name, el.getAttribute("type"),
      el.getAttribute("formaction"), el.form?.action, el.getAttribute("href")]);
  }
  globalThis.aiBridgeTab = request => {
    if (request.action === "list") {
      targets = new Map();
      listedUrl = location.href;
      const controls = [];
      const encoder = new TextEncoder();
      let bytes = 0;
      for (const el of document.querySelectorAll(selector)) {
        const role = kind(el);
        if (!role || !available(el) || (role === "field" && el.readOnly)) continue;
        if (controls.length === 100) return {controls, partial: true};
        const target = request.listId.slice(0, -4) + controls.length.toString(16).padStart(4, "0");
        const control = {target, role, label: label(el, role)};
        if (role === "select") control.options = Array.from(el.options).slice(0, 30)
          .map(option => ({label: option.label.slice(0, 80), value: option.value.slice(0, 80)}));
        bytes += encoder.encode(JSON.stringify(control)).length + 1;
        if (bytes > 100 * 1024) return {controls, partial: true};
        targets.set(target, {el, identity: identity(el, role)});
        controls.push(control);
      }
      return {controls, partial: false};
    }
    const item = targets.get(request.target);
    if (!item || listedUrl !== location.href) throw Error("Stale target. List the tab controls again.");
    const el = item.el;
    const role = kind(el);
    if (!role || !available(el) || identity(el, role) !== item.identity)
      throw Error("The control changed. List the tab controls again.");
    el.scrollIntoView({block: "nearest", inline: "nearest", behavior: "instant"});
    const r = el.getBoundingClientRect();
    const x = (Math.max(0, r.left) + Math.min(innerWidth, r.right)) / 2;
    const y = (Math.max(0, r.top) + Math.min(innerHeight, r.bottom)) / 2;
    if (!el.contains(document.elementFromPoint(x, y))) throw Error("The control is covered.");
    if (request.action === "click" && role === "button") {
      el.click();
      return {clicked: true};
    }
    if (request.action !== "fill" || role === "button" || el.readOnly ||
        typeof request.value !== "string" || [...request.value].length > 5000)
      throw Error("This control cannot be filled.");
    if (role === "select" && !Array.from(el.options).some(o => o.value === request.value && !o.matches(":disabled")))
      throw Error("The option is unavailable.");
    const proto = role === "select" ? HTMLSelectElement.prototype :
      el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, request.value);
    el.dispatchEvent(new Event("input", {bubbles: true, composed: true}));
    el.dispatchEvent(new Event("change", {bubbles: true}));
    if (!el.isConnected || el.value !== request.value) throw Error("Field changed. Check the result before retrying.");
    return {filled: true};
  };
  addEventListener("pagehide", () => {
    targets.clear();
    chrome.runtime.sendMessage({action: "document_closed"}).catch(() => {});
  });
  return location.origin;
})();
