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

## Keeping it in Firefox (signing)

Firefox removes an unsigned extension when it closes. Mozilla signs it for free, without
listing it anywhere:

1. `scripts/firefox-package.sh` makes `mnemosyne-firefox-<version>.zip`.
2. On addons.mozilla.org, sign in, open the Developer Hub, press *Submit a New Add-on*, pick
   **On your own** (not listed on the site) and upload the zip. It asks no questions about data:
   the manifest says it collects none.
3. Mozilla checks it automatically (usually minutes) and gives a signed `.xpi`. Open that file in
   Firefox (or drag it onto a Firefox window) and confirm.
4. In Mnemosyne, **Browser extension → Set up** for Firefox once, so Firefox can find the app.

Each upload needs a new version number: after changing the extension, raise the version in
both manifests and in `src-tauri/Cargo.toml` (a test checks they match), then sign again.
Firefox 140 or newer (also Tor Browser and LibreWolf on 140).
