function locateElement(target, focus) {
  const w = window;
  const state = w.__aiBridge ?? (w.__aiBridge = { refs: [], ids: /* @__PURE__ */ new WeakMap() });
  const byRef = /^e(\d+)$/.exec(target.trim());
  const el = byRef ? state.refs[Number(byRef[1]) - 1] : document.querySelector(target);
  if (!el) throw new Error(byRef ? `${target} is not a ref page_layout gave on this page` : `Nothing matches ${target}`);
  if (!el.isConnected) throw new Error(`${target} is no longer on the page; run page_layout again`);
  let ref = state.ids.get(el);
  if (!ref) {
    state.refs.push(el);
    ref = `e${state.refs.length}`;
    state.ids.set(el, ref);
  }
  el.scrollIntoView({ block: "center", inline: "center" });
  const rect = el.getBoundingClientRect();
  if (rect.width === 0 || rect.height === 0) throw new Error(`${target} (${el.tagName.toLowerCase()}) takes no space on the page`);
  const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;
  const describe = (node) => `${node.tagName.toLowerCase()}${node.id ? `#${node.id}` : ""}${Array.from(node.classList).slice(0, 2).map((c) => `.${c}`).join("")}`;
  const hit = document.elementFromPoint(x, y);
  const covered = hit && hit !== el && !el.contains(hit) && !hit.contains(el) ? describe(hit) : void 0;
  const text = (el.innerText ?? el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 60);
  const result = {
    ref,
    tag: describe(el),
    text,
    x,
    y,
    box: [rect.left + window.scrollX, rect.top + window.scrollY, rect.width, rect.height].map((v) => Math.round(v * 10) / 10),
    ...covered ? { covered } : {}
  };
  if (!focus) return result;
  const html = el;
  const field = el;
  const isField = (el.tagName === "INPUT" || el.tagName === "TEXTAREA") && !field.readOnly && !field.disabled;
  if (!isField && !html.isContentEditable) throw new Error(`${target} (${describe(el)}) does not take text`);
  html.focus();
  if (focus.clear) {
    if (isField) field.select();
    else {
      const range = document.createRange();
      range.selectNodeContents(el);
      const selection = window.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(range);
    }
  } else if (isField) {
    const end = field.value.length;
    try {
      field.setSelectionRange(end, end);
    } catch {
    }
  }
  return { ...result, editable: true };
}