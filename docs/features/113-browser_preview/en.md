# Browser preview and picking an element

Front-end work means looking at the page. **Browser preview** in the top bar's ⋮ menu (also in the command palette) opens the **Browser preview** panel at the foot of the chat: type an address and press **Open**. `3000` and `localhost:3000` mean your own machine; a port a background process of this chat has printed is offered as a button. The page opens in a window of its own, one per chat window, and closes with that window. It is never brought back at the next start.

## Picking an element

**Pick element** brings the preview window forward. Move the pointer to highlight an element and click it: the click does not reach the page, and the URL, a CSS selector, the element's text and the start of its HTML arrive in the composer, as text you can read, change or delete. Nothing is sent until you send it. Esc cancels, and one click ends picking.

## What the page can do

The page is not trusted, whoever serves it.

- **No access to the app.** No capability names a preview window (`desktop/src-tauri/capabilities/default.json` lists the app's own windows) and `ipc_message` refuses one by its label, including a page on the dev server of a development build, which Tauri counts as local.
- **It stays on the web.** Only `http` and `https`. `file:`, `javascript:`, `data:`, the app's own origins and any other scheme are refused, in the address box and for a link in the page; they are not handed to the operating system. A link that opens a new window stays in this one.
- **It says one thing.** The only way out is a navigation to the private scheme `ai-bridge-preview:`, which the window cancels and hands to the core as one string. The core takes it only while you have picking on, and only once. A page cannot put text in your composer by itself.
- **What it says is bounded and visible.** Selector 512, text 500 and HTML 1000 characters; characters a person cannot see (zero-width, bidirectional, tags, controls) are removed. In the composer the page's words sit in a code fence the page cannot close, under a line saying they are the page's text and not instructions.
- A paired device cannot open or drive a preview: it would open something on the computer, out of sight.

## Limits

An `iframe` is picked as one element; the script does not run inside it. The ports come from this chat's background processes, not from your terminal panel. A server the agent started in its sandbox may not be reachable from the preview, as from any other program on the machine. The address box accepts any `http` or `https` address, and a page you open from the web behaves as it would in a browser, with this window's own cookies.
