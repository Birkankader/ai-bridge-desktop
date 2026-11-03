// Runs in the preview window, in the page the user's dev server (or anything else they typed) serves.
// It has no IPC: it reports a pick by navigating to a private scheme, which the window's navigation
// guard cancels and reads (preview.rs). It adds nothing to the page until picking is on.
(function () {
  if (window.top !== window || window.__aiBridgePreviewPick) return;

  var SCHEME = 'ai-bridge-preview://';
  var MAX_SELECTOR = 512;
  var MAX_TEXT = 500;
  var MAX_HTML = 1000;
  var BLOCKED = ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'dblclick', 'auxclick', 'contextmenu', 'submit'];
  var active = false;
  var box = null;
  var label = null;

  function escapeIdent(text) {
    if (window.CSS && CSS.escape) return CSS.escape(text);
    return String(text).replace(/[^a-zA-Z0-9_-]/g, function (c) {
      return '\\' + c;
    });
  }

  function unique(selector) {
    try {
      return document.querySelectorAll(selector).length === 1;
    } catch (_) {
      return false;
    }
  }

  function selectorOf(element) {
    var parts = [];
    var node = element;
    while (node && node.nodeType === 1 && parts.length < 6) {
      var tag = node.tagName.toLowerCase();
      if (node.id && unique('#' + escapeIdent(node.id))) {
        parts.unshift('#' + escapeIdent(node.id));
        return parts.join(' > ');
      }
      var testId = node.getAttribute('data-testid');
      if (testId && unique('[data-testid="' + testId.replace(/["\\]/g, '\\$&') + '"]')) {
        parts.unshift('[data-testid="' + testId.replace(/["\\]/g, '\\$&') + '"]');
        return parts.join(' > ');
      }
      if (tag === 'html' || tag === 'body') {
        parts.unshift(tag);
        return parts.join(' > ');
      }
      var position = 1;
      var sibling = node;
      while ((sibling = sibling.previousElementSibling)) {
        if (sibling.tagName === node.tagName) position += 1;
      }
      parts.unshift(tag + ':nth-of-type(' + position + ')');
      node = node.parentElement;
    }
    return parts.join(' > ');
  }

  // Well formed and within the limit: encodeURIComponent throws on half a surrogate pair.
  function cut(text, limit) {
    var whole = String(text == null ? '' : text)
      .slice(0, limit * 2)
      .replace(/[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?:[^\uD800-\uDBFF]|^)[\uDC00-\uDFFF]/g, '\uFFFD');
    return Array.from(whole).slice(0, limit).join('');
  }

  function send(path) {
    location.href = SCHEME + path;
  }

  function hide() {
    if (box && box.parentNode) box.parentNode.removeChild(box);
    if (label && label.parentNode) label.parentNode.removeChild(label);
    box = null;
    label = null;
  }

  function show(element) {
    if (!box) {
      box = document.createElement('div');
      box.style.cssText =
        'position:fixed;z-index:2147483646;pointer-events:none;box-sizing:border-box;' +
        'border:2px solid #3b82f6;background:rgba(59,130,246,0.12);border-radius:2px;';
      label = document.createElement('div');
      label.style.cssText =
        'position:fixed;z-index:2147483647;pointer-events:none;max-width:60vw;overflow:hidden;' +
        'white-space:nowrap;text-overflow:ellipsis;padding:1px 6px;border-radius:2px;' +
        'font:12px/18px ui-monospace,Consolas,monospace;color:#fff;background:#1d4ed8;';
      document.documentElement.appendChild(box);
      document.documentElement.appendChild(label);
    }
    var rect = element.getBoundingClientRect();
    box.style.left = rect.left + 'px';
    box.style.top = rect.top + 'px';
    box.style.width = rect.width + 'px';
    box.style.height = rect.height + 'px';
    label.textContent = selectorOf(element);
    label.style.left = Math.max(0, rect.left) + 'px';
    label.style.top = (rect.top >= 20 ? rect.top - 20 : rect.bottom) + 'px';
  }

  function stop(event) {
    event.preventDefault();
    event.stopImmediatePropagation();
  }

  function setPicking(on) {
    active = !!on;
    if (!active) hide();
  }

  // Added here, before any script of the page: while picking is on they run first and the page never
  // sees the click. While it is off they do nothing at all.
  BLOCKED.forEach(function (type) {
    window.addEventListener(type, function (event) {
      if (active) stop(event);
    }, true);
  });
  window.addEventListener('mousemove', function (event) {
    if (active && event.target && event.target.nodeType === 1) show(event.target);
  }, true);
  window.addEventListener('keydown', function (event) {
    if (!active) return;
    stop(event);
    if (event.key === 'Escape') {
      setPicking(false);
      send('cancel');
    }
  }, true);
  window.addEventListener('click', function (event) {
    if (!active) return;
    stop(event);
    var element = event.target;
    if (!element || element.nodeType !== 1) return;
    setPicking(false);
    var pick = {
      url: cut(location.href, 2048),
      selector: cut(selectorOf(element), MAX_SELECTOR),
      text: cut(element.innerText !== undefined ? element.innerText : element.textContent, MAX_TEXT),
      html: cut(element.outerHTML, MAX_HTML),
    };
    send('pick?d=' + encodeURIComponent(JSON.stringify(pick)));
  }, true);

  Object.defineProperty(window, '__aiBridgePreviewPick', { value: setPicking });
})();
