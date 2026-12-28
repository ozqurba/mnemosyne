# Mnemosyne browser extension

Reads the page in the current tab into a node of a Mnemosyne case. Set it up from the app
(top left → **Browser extension**); the app writes these files with the right `manifest.json`
for the browser (`manifest.firefox.json` or `manifest.chromium.json`) and registers itself as
the native messaging host `io.github.ozqurba.mnemosyne`.

- `popup.html`, `popup.js`, `popup.css`: the only page. Talks to the app with
  `runtime.sendNativeMessage`: `hello`, `cases`, `nodes`, `context`, `visits` (the visit list,
  read-only), `send`. **Open next** opens the next listed page with `tabs.create`.
- `reader.js`: `readPage()`, run in the tab with `scripting.executeScript` when you press
  **Read this page**. It only reads the page.

Permissions: `activeTab`, `scripting`, `nativeMessaging`, `storage`. No host permissions, no
content scripts, no background script. The `key` in the Chromium manifest fixes its id
(`opnnacfikehmgiodilhohkjlefhgkfjb`), which the host manifest allows; Firefox's id is
`mnemosyne@ozqurba.github.io`.
