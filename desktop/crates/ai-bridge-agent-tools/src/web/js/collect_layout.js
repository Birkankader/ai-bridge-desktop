function collectLayout(options) {
  const w = window;
  const state = w.__aiBridge ?? (w.__aiBridge = { refs: [], ids: /* @__PURE__ */ new WeakMap() });
  const refOf = (el) => {
    let ref = state.ids.get(el);
    if (!ref) {
      state.refs.push(el);
      ref = `e${state.refs.length}`;
      state.ids.set(el, ref);
    }
    return ref;
  };
  const find = (target) => {
    const byRef = /^e(\d+)$/.exec(target.trim());
    const el = byRef ? state.refs[Number(byRef[1]) - 1] : document.querySelector(target);
    if (!el) throw new Error(byRef ? `${target} is not a ref page_layout gave on this page` : `Nothing matches ${target}`);
    if (!el.isConnected) throw new Error(`${target} is no longer on the page; run page_layout again`);
    return el;
  };
  const SKIP = /* @__PURE__ */ new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "HEAD", "META", "LINK", "TITLE", "BR", "WBR", "SOURCE", "TRACK"]);
  const SHOWN = /* @__PURE__ */ new Set([
    "A",
    "BUTTON",
    "INPUT",
    "SELECT",
    "TEXTAREA",
    "IMG",
    "SVG",
    "CANVAS",
    "VIDEO",
    "IFRAME",
    "LABEL",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "LI",
    "TD",
    "TH",
    "SUMMARY",
    "DIALOG",
    "PROGRESS",
    "METER",
    "HR"
  ]);
  const TEXT_TAGS = /* @__PURE__ */ new Set(["INPUT", "TEXTAREA", "SELECT", "BUTTON"]);
  const transparent = (color) => !color || color === "transparent" || /^rgba\(.*,\s*0\)$/.test(color);
  const px = (value) => parseFloat(value) || 0;
  const round = (value) => Math.round(value * 10) / 10;
  const sides = (values) => {
    const [t, r, b, l] = values;
    if (t === r && r === b && b === l) return t;
    if (t === b && r === l) return `${t} ${r}`;
    if (r === l) return `${t} ${r} ${b}`;
    return `${t} ${r} ${b} ${l}`;
  };
  const sx = window.scrollX, sy = window.scrollY;
  let walked = 0;
  const build = (el, forced) => {
    if (SKIP.has(el.tagName.toUpperCase()) || walked++ > 2e4) return null;
    const cs = getComputedStyle(el);
    if (cs.display === "none") return null;
    const children = [];
    const kids = [...Array.from(el.children), ...Array.from(el.shadowRoot?.children ?? [])];
    if (el.tagName.toUpperCase() !== "SVG" && el.tagName.toUpperCase() !== "SELECT") {
      for (const child of kids) {
        const item2 = build(child, false);
        if (item2) children.push(item2);
      }
    }
    const rect = el.getBoundingClientRect();
    const visible = rect.width > 0 && rect.height > 0 && cs.visibility !== "hidden" && parseFloat(cs.opacity) > 0;
    const tag = el.tagName.toUpperCase();
    let text = "";
    for (const node of Array.from(el.childNodes)) if (node.nodeType === 3) text += node.textContent ?? "";
    text = text.replace(/\s+/g, " ").trim();
    const input = el;
    let placeholder;
    if (tag === "INPUT" || tag === "TEXTAREA") {
      text = input.type === "password" ? input.value ? "\u2022\u2022\u2022" : "" : input.value ?? "";
      placeholder = input.placeholder || void 0;
    } else if (tag === "SELECT") {
      const select = el;
      text = select.selectedOptions[0]?.textContent?.trim() ?? "";
    }
    const borderWidths = ["top", "right", "bottom", "left"].map((side) => px(cs.getPropertyValue(`border-${side}-width`)));
    const bordered = cs.borderStyle !== "none" && borderWidths.some((width) => width > 0) && !transparent(cs.borderColor);
    const visual = !transparent(cs.backgroundColor) || cs.backgroundImage !== "none" || bordered || cs.boxShadow !== "none";
    const marked = SHOWN.has(tag) || el.hasAttribute("role") || el.hasAttribute("aria-label") || el.isContentEditable && !el.parentElement?.isContentEditable;
    const self = forced || visible && (marked || visual || text.length > 0);
    const container = visible && /flex|grid/.test(cs.display);
    const item = { el, record: null, self, textOnly: self && !forced && !marked && !visual, container, children, keep: false };
    if (!visible && !forced) return item;
    const css = {};
    const put = (name, value, skip) => {
      if (value && !skip.includes(value)) css[name] = value;
    };
    put("display", cs.display, ["block", "inline"]);
    put("position", cs.position, ["static"]);
    if (cs.position !== "static") for (const side of ["top", "right", "bottom", "left"]) put(side, cs.getPropertyValue(side), cs.position === "relative" ? ["auto", "0px"] : ["auto"]);
    if (/flex/.test(cs.display)) {
      put("flex-direction", cs.flexDirection, []);
      put("flex-wrap", cs.flexWrap, ["nowrap"]);
    }
    if (/flex|grid/.test(cs.display)) {
      put("justify-content", cs.justifyContent, ["normal", "flex-start", "start"]);
      put("align-items", cs.alignItems, ["normal", "stretch"]);
      put("gap", cs.gap, ["normal", "0px", "normal normal"]);
    }
    if (/grid/.test(cs.display)) put("grid-template-columns", cs.gridTemplateColumns, ["none"]);
    put("align-self", cs.alignSelf, ["auto"]);
    put("flex-grow", cs.flexGrow, ["0"]);
    put("margin", sides(["top", "right", "bottom", "left"].map((side) => cs.getPropertyValue(`margin-${side}`))), ["0px"]);
    put("padding", sides(["top", "right", "bottom", "left"].map((side) => cs.getPropertyValue(`padding-${side}`))), ["0px"]);
    if (bordered) put("border", `${sides(borderWidths.map((width) => `${width}px`))} ${cs.borderStyle.split(" ")[0]} ${cs.borderColor.split(/ (?=rgb)/)[0]}`, []);
    put("border-radius", cs.borderRadius, ["0px"]);
    put("background-color", cs.backgroundColor, ["rgba(0, 0, 0, 0)", "transparent"]);
    if (cs.backgroundImage !== "none") css["background-image"] = cs.backgroundImage.slice(0, 80);
    if (text || TEXT_TAGS.has(tag)) {
      put("color", cs.color, []);
      css.font = `${cs.fontSize}/${cs.fontWeight} ${cs.fontFamily.split(",")[0].replace(/["']/g, "").trim()}`;
      put("line-height", cs.lineHeight, ["normal"]);
      put("text-align", cs.textAlign, ["start", "left"]);
      put("white-space", cs.whiteSpace, ["normal"]);
      put("text-overflow", cs.textOverflow, ["clip"]);
    }
    put("vertical-align", cs.verticalAlign, ["baseline"]);
    put("overflow", cs.overflow, TEXT_TAGS.has(tag) ? ["visible", "visible visible", "clip"] : ["visible", "visible visible"]);
    put("opacity", cs.opacity, ["1"]);
    put("z-index", cs.zIndex, ["auto"]);
    put("transform", cs.transform, ["none"]);
    if (cs.boxShadow !== "none") css["box-shadow"] = cs.boxShadow.slice(0, 60);
    put("cursor", cs.cursor, ["auto", "default", "text"]);
    const record = {
      ref: "",
      parent: -1,
      tag: tag.toLowerCase(),
      box: [round(rect.left + sx), round(rect.top + sy), round(rect.width), round(rect.height)],
      css
    };
    if (el.id) record.id = el.id;
    const classes = Array.from(el.classList).slice(0, 4);
    if (classes.length) record.classes = classes;
    const role = el.getAttribute("role");
    if (role) record.role = role;
    const label = el.getAttribute("aria-label") ?? el.getAttribute("alt") ?? el.getAttribute("title");
    if (label) record.label = label.slice(0, 80);
    if (text) record.text = text.length > 80 ? `${text.slice(0, 79)}\u2026` : text;
    if (placeholder) record.placeholder = placeholder.slice(0, 80);
    if (tag === "INPUT" && input.type !== "text") record.type = input.type;
    if (el.disabled) record.disabled = true;
    if (tag === "INPUT" && (input.type === "checkbox" || input.type === "radio")) record.checked = input.checked;
    const html = el;
    if (tag !== "HTML" && tag !== "BODY" && html.clientWidth > 0 && (html.scrollWidth > html.clientWidth + 1 || html.scrollHeight > html.clientHeight + 1)) {
      const clipped = /hidden|clip/.test(cs.overflow) || cs.textOverflow === "ellipsis";
      const scrolls = /auto|scroll/.test(cs.overflow);
      const spills = html.scrollWidth > html.clientWidth + 2 || html.scrollHeight > html.clientHeight + 2;
      if (clipped || scrolls || spills) {
        record.overflow = { kind: clipped ? "cut" : scrolls ? "scrolls" : "spills", width: html.scrollWidth, height: html.scrollHeight, clientWidth: html.clientWidth, clientHeight: html.clientHeight };
      }
    }
    item.record = record;
    return item;
  };
  const shown = (item) => item.children.flatMap((child) => child.keep ? [child] : shown(child));
  const decide = (item) => {
    item.children.forEach(decide);
    item.keep = !!item.record && (item.self || item.container && shown(item).length >= 2);
    const below = shown(item);
    if (item.keep && item.record && !item.record.text && below.length === 1 && below[0].textOnly && shown(below[0]).length === 0 && below[0].record?.text) {
      item.record.text = below[0].record.text;
      for (const key of ["color", "font", "line-height", "text-align", "white-space", "text-overflow"]) {
        const value = below[0].record.css[key];
        if (value) item.record.css[key] = value;
      }
      below[0].keep = false;
    }
  };
  const root = options.target ? find(options.target) : document.body ?? document.documentElement;
  const top = build(root, true);
  const nodes = [];
  let total = 0;
  if (top) {
    decide(top);
    const flatten = (item, parent) => {
      if (item.keep && item.record) {
        total++;
        if (nodes.length < options.maxNodes) {
          item.record.ref = refOf(item.el);
          item.record.parent = parent;
          nodes.push(item.record);
          parent = nodes.length - 1;
        }
      }
      for (const child of item.children) flatten(child, parent);
    };
    flatten(top, -1);
  }
  const doc = document.documentElement;
  return {
    url: location.href,
    title: document.title,
    viewport: [window.innerWidth, window.innerHeight],
    document: [Math.max(doc.scrollWidth, document.body?.scrollWidth ?? 0), Math.max(doc.scrollHeight, document.body?.scrollHeight ?? 0)],
    scroll: [sx, sy],
    nodes,
    total
  };
}