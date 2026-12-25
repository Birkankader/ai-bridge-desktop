# Browser preview and picking an element

Front-end work means looking at the page. **Preview** is one of the panels beside the chat: open them with the panels button at the end of the top bar and pick the **Preview** tab, or type "Preview" in the command palette (`Ctrl+K`). While the panels are docked at the foot of the chat, it is in the top bar's ⋮ menu too. Type an address and press **Open**. `3000` and `localhost:3000` mean your own machine; a port a background process of this chat has printed is offered as a button.

**The page opens inside the app, in the panel itself**, under the panel's own address bar. It no longer opens a window of its own. Resize the panel and the page follows; dock the panels at the bottom and it is shown there. There is one preview per chat window, it ends with that window, and it is never brought back at the next start.

The bar has four controls: the address with **Open**, **Reload**, **Pick element** and **Close preview**. Closing the panel only hides the page, which stays as it was; **Close preview** ends it.

## Picking an element

**Pick element** gives the page the keyboard and the next click. Move the pointer to highlight an element and click it: the click does not reach the page, and the URL, a CSS selector, the element's text and the start of its HTML arrive in the composer, as text you can read, change or delete. Nothing is sent until you send it. Esc cancels, and one click ends picking.

## When the page steps aside

The page is drawn by a web view of its own, laid over the panel. Such a view is always above the app's own page, so it is hidden for as long as something of the app's is drawn where it would be: a menu, a dialog, the command palette, a notice, the chat list as a drawer on a narrow window. It comes back when that is gone, with the page as it was. It is hidden the same way while you drag the edge of the side panel or a panel's grip, and comes back when you let go.

## What the page can do

The page is not trusted, whoever serves it.

- **No access to the app.** A preview is a second web view inside the chat window, under a label of its own. No capability names it (`desktop/src-tauri/capabilities/default.json` lists the app's own pages by web view, never by window) and `ipc_message` refuses any web view that is not its window's own page, including a page on the dev server of a development build, which Tauri counts as local.
- **It stays on the web.** Only `http` and `https`. `file:`, `javascript:`, `data:`, the app's own origins and any other scheme are refused, in the address box and for a link in the page; they are not handed to the operating system. A link that opens a new window stays in this view.
- **It stays in its box.** It is drawn only inside the panel's viewport, under the panel's own bar. It cannot cover the app's title bar, the chat or an approval card.
- **It says one thing.** The only way out is a navigation to the private scheme `ai-bridge-preview:`, which the app cancels and hands to the core as one string. The core takes it only while you have picking on, and only once. A page cannot put text in your composer by itself.
- **What it says is bounded and visible.** Selector 512, text 500 and HTML 1000 characters; characters a person cannot see (zero-width, bidirectional, tags, controls) are removed. In the composer the page's words sit in a code fence the page cannot close, under a line saying they are the page's text and not instructions.
- A paired device cannot open, place or drive a preview: it is drawn on the computer, out of sight.

## Limits

- An `iframe` is picked as one element; the script does not run inside it.
- The ports come from this chat's background processes, not from your terminal panel.
- A server the agent started in its sandbox may not be reachable from the preview, as from any other program on the machine.
- The address box accepts any `http` or `https` address, and a page you open from the web behaves as it would in a browser, with the app's own cookies for previews.
- While the keyboard is in the page, the app's own shortcuts (Ctrl+K and the others) go to the page. Click in the app to have them back.
- There is no back or forward button yet: use the page's own links, or type the address.
- Checked on Windows (WebView2). On Linux and macOS the app builds with the same code; an embedded web view there was not looked at.

## History

Until 0.35.0 the page opened in a window of its own. It was moved into the panel on 2026-11-12 at the user's request.
