# Mnemosyne

> "...a block of wax... the gift of Memory, the mother of the Muses." (Plato, *Theaetetus*)

A detective board for investigations: link graph in the middle, case info on the left,
screenshots and notes on the right, tool runs and a terminal at the bottom. Linux only for now.
Design notes and milestones: [PLAN.md](PLAN.md).

Mnemosyne runs the tools you point it at (Sherlock, Holehe, Maigret, SpiderFoot…) and keeps what
they find. Use it on your own data, on cases you are allowed to work, and within the law where
you are.

## Install

**Packages:** take one from [Releases](https://github.com/ozqurba/mnemosyne/releases).

| System | File | Note |
|---|---|---|
| Linux | `.deb`, `.rpm` or `.AppImage` | |
| Windows 10/11 | `.msi` or `-setup.exe` | Not signed: SmartScreen asks once, *More info* → *Run anyway* |
| macOS 10.15+ | `.dmg` (Intel and Apple silicon) | Not signed: right-click the app → *Open* the first time |

Packages install `mnemosyne` only; for the short `mnemo push` command on Linux, add
`ln -s "$(command -v mnemosyne)" ~/.local/bin/mnemo` (or use `mnemosyne push`, which is the same).
Web capture works on Linux only for now; everything else works on all three.

**Updates:** click **Mnemosyne** at the top left, then **Check for updates**. It asks
api.github.com for the newest release and links to it; nothing is checked unless you press the
button or tick *Check when Mnemosyne starts*. Installed from a release package (AppImage, the
Windows installer, the macOS app), **Install and restart** downloads it, checks it against
Mnemosyne's signing key and installs it; a copy built from source shows the link instead.

**From source:**

```bash
./install.sh
```

Builds a release binary and installs it for your user (`~/.local/bin/mnemosyne`, `mnemo`, app
menu, icon; no sudo). Needs Rust (`rustup`), Node 20.19+ and the WebKitGTK dev packages:

```bash
# Fedora
sudo dnf install webkit2gtk4.1-devel gtk3-devel librsvg2-devel libappindicator-gtk3-devel libsoup3-devel
# Debian, Ubuntu
sudo apt install libwebkit2gtk-4.1-dev build-essential libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

The tools themselves are not bundled. Install the ones you want (`dig`, `whois`,
`pipx install sherlock-project`, `pipx install maigret`, `pipx install holehe`, SpiderFoot);
buttons for missing ones are greyed out.

## Run while developing

```bash
npm install
npm run tauri dev
```

| Variable / flag | What it does |
|---|---|
| `MNEMOSYNE_ROOT` | Folder for cases. Else the path written in `<config>/mnemosyne/root`, else `~/Mnemosyne` |

`<config>` is `~/.config` on Linux, `~/Library/Application Support` on macOS and
`%APPDATA%` on Windows; your own tools live in `<config>/mnemosyne/tools/`.
| `--case <slug>` or `MNEMOSYNE_CASE` | Open this case at start |

## Desktops

On Linux it runs on Wayland (Hyprland, Sway, GNOME, KDE) and X11. At start it sets safe WebKitGTK
defaults (`WEBKIT_DISABLE_DMABUF_RENDERER=1`, `GDK_BACKEND=wayland,x11`, and NVIDIA fixes);
anything you set yourself wins. The window has no minimum size, so tiling layouts work.

Hyprland draws every window a little see-through if `active_opacity` is below 1.
To keep the board solid:

```lua
hl.window_rule({ match = { class = "mnemosyne" }, opacity = "1 override" })
```

## Use

| Key | Action |
|---|---|
| Double-click graph, `A` | Add node |
| `L` | Link two selected nodes (first → second) |
| `Del` | Delete selected |
| `F` | Fit graph |
| `N` | New note |
| `Ctrl+V` | Paste a screenshot (photo) or text (note) |
| `Ctrl+Z` / `Ctrl+Shift+Z` (or `Ctrl+Y`) | Undo / redo: adding, editing, deleting, merging, moving, pinning, imports. History lasts until the case is closed |
| Shift+click, Shift+drag | Select many; the left panel offers Merge |
| `Ctrl+J` | Show or hide the terminal and tool runs |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copy / paste in the terminal |
| `Enter` in search | Select the first match and centre it |

Drag a photo or note from the right panel onto a node to link it; it then appears next to that
node on the graph. Hover a node to see all its fields, notes and evidence.

### Analysis and filters

- **Filter** (graph toolbar) hides node types, low-confidence nodes and links, or anything added
  outside a date range. Clicking a type under *On the board* hides it too. Nothing is deleted.
- Select two nodes and press **Shortest path**: the fewest links between them, in any direction,
  drawn in red and listed step by step.
- With nothing selected, the left panel lists the **most connected** nodes, the **brokers**
  (nodes that many shortest paths go through: the shared server, the middleman) and the separate
  **groups** on the board. Click one to see it; `Esc` clears.

**Timeline** (a tab in the bottom panel) lists everything that has a date, oldest first: links
with a date, dates written in node fields (whois *created*, *updated*…) and when evidence was
captured; tick **Added** to include when each node was put on the board. Type a word or a date
such as `2015-02` to narrow it. Click an event to select and show its nodes on the graph.

All of these use what the filter shows, so "is there still a path without the low-confidence
links?" is one click.

### Tools and the terminal

Select a node: **Run a tool** in the left panel lists the tools that take its type.

| Tool | Takes | Adds |
|---|---|---|
| dig | Domain, Host, IP | A/AAAA, MX, NS, CNAME, PTR as links; TXT as a field |
| whois | Domain, Host, IP | registrar, dates, name servers, netblock, ASN, owner, abuse email |
| Sherlock | Username | accounts found (needs Sherlock 0.16+: `pipx install sherlock-project`) |
| Maigret | Username | accounts with profile fields (top 500 sites) |
| Holehe | Email | sites where the email is registered |
| SpiderFoot | Domain, Host, IP, Email, Username | passive scan results (slow) |

Output streams into **Tool runs** at the bottom. When the run ends, a review window lists what it
found: untick what is wrong, change a type if needed, then **Add to graph**. A tool that is not
installed shows a greyed-out button.

**+ Terminal** opens your own shell in the case folder. Run anything, select the output (or select
nothing to use the recent output) and press **Send to graph**: domains, hosts, IPs, netblocks,
ASNs, URLs, emails, hashes and wallets are picked out (defanged `hxxp`/`[.]` too) and shown in the
same review window. If one node is selected, the new nodes can be linked to it.

### Opening links

A node that points at a web page (an account Sherlock found, a URL, a domain, a field holding a
link) lists it under **Open in browser**, at the top of the node panel. The first click asks
which browser opens links: Mnemosyne lists the ones installed (Firefox, LibreWolf, Tor Browser,
Mullvad, Brave, Chromium, Chrome, Vivaldi, Edge, Flatpak ones too) and opens a private window
where the browser has one. The site sees that browser, its IP, VPN and cookies, so a browser
kept for cases is safest. Change it with the name at the top left. Only `http` and `https`
links open.

Tools that connect to the target itself (nmap, traceroute, httpx: `active = true` in the tool
file) ask before every run.

### Browser extension

On a profile or any page, the Mnemosyne button in Firefox or Chromium reads the page into a
node of your case:

1. Pick the case and the node (search: `ozqurex`, `example.org`…). The extension asks Mnemosyne
   what the node is already linked to.
2. **Read this page** lists where the case's own values appear on the page, then what is new:
   emails, phones, profiles on other sites (GitHub, X, Instagram, Telegram, LinkedIn, Mastodon…),
   wallets and IPs, each with the words around it. Values the case already has start unticked.
3. **Send to Mnemosyne**: the ticked ones, the page itself (a URL node with its title and
   description) and a screenshot of the visible part come to the review window. The screenshot is
   kept as a photo, pinned to the node.

`Alt+Shift+M` opens it. It reads only the tab it is used on, only when asked (no access to sites
otherwise), and talks to nothing but Mnemosyne on this computer: the browser starts Mnemosyne as a
*native messaging host*, a program it talks to over a pipe, so no port is opened, and only this
extension may start it.

Set it up from the name at the top left → **Browser extension** → **Set up** next to the browser.
This writes the extension into Mnemosyne's data folder and tells the browser where Mnemosyne is
(a small file in the browser's folder; on Windows a registry key). Then load it:

- **Chromium, Chrome, Brave, Vivaldi, Edge**: open `chrome://extensions`, turn on *Developer
  mode*, press *Load unpacked* and pick the folder shown.
- **Firefox, LibreWolf**: open `about:debugging#/runtime/this-firefox`, press *Load Temporary
  Add-on* and pick `manifest.json` in the folder shown. Firefox forgets it when it closes; to
  keep it, sign it for yourself on addons.mozilla.org (free, "On your own"), then install the
  signed file: `scripts/firefox-package.sh` makes the zip, `extension/README.md` has the steps.

Browsers installed as Flatpaks cannot start programs outside their sandbox, so the extension
does not work in them. The extension's source is in `extension/`.

### Leads and the visit list

The **Leads** tab at the bottom lists what the case has not done yet. These are plain rules,
not guesses:

- a username not searched on other sites (no Sherlock or Maigret run), an email not checked
  (no Holehe or Have I Been Pwned), a domain with no dig or whois, an IP with no passive lookup;
- a handle hidden in an email (`mira.k@example.org` → try the username `mira.k`);
- the same avatar, name, location or phone on profiles that are not linked to each other;
- profiles a tool found but you never opened (no screenshot, not read with the extension);
- nodes linked to nothing, and people with no photo or note behind them.

Each lead has one button for the next step: **Run Maigret**, **Add Username mira.k**,
**Link them…** (asks first, low confidence), **Add to the visit list**. Nothing runs or opens
by itself. **Put aside** hides a lead for this case (Ctrl+Z brings it back).

The **visit list** on the right is the pages to look at by hand. **Open next** opens the next one
in the browser you picked; **+ visit list** next to a node's links adds one. With the browser
extension the list follows you: the popup shows how many pages are left and opens the next one,
picks the node a listed page belongs to, and a page you send is ticked off. There is no crawler
and no headless browser: you open every page yourself, as yourself.

### Case report

**Report** in the graph toolbar makes one page about the case, or about the selected nodes (and,
if you like, what they link to): your findings at the top, in your own words (kept with the case),
then the graph picture, every node with its fields and where it came from (tool, time, command),
the links, the photos and notes with their SHA-256, the timeline, and the tools used. **Leave
out people** works as in Export.

It is saved as `exports/<time>/report.html`, with copies of its photos in `evidence/` (each checked
against its SHA-256 first) and `graph.png`. The page loads nothing from the web: no scripts, no
fonts, no remote images, and web addresses are plain text. **Open report** opens it with your
system's program for HTML files; print it to a file there for a PDF.

### Locked cases

A case holds names, addresses and photos of real people. If your disk is not encrypted, or the
computer is shared, **Lock this case…** (left panel, under the case's question) turns it into one
encrypted file, `<root>/<slug>.mnemo`, opened with a passphrase. It is encrypted with
[age](https://age-encryption.org) (scrypt from the passphrase, then ChaCha20-Poly1305): a wrong
passphrase, or a changed byte, opens nothing. Nothing of the case is readable in the file, not
even its title; the case list shows only the file name.

- **Opening** asks the passphrase, then unpacks the case into a working folder only you can read:
  on Linux under `$XDG_RUNTIME_DIR`, which is kept in memory; on Windows and macOS in your temp
  folder, which is on the disk (encrypt the disk too if that matters: BitLocker, FileVault).
- **Saving**: changes go back into the encrypted file every minute, with **Save now**, and when
  the window closes; then the working folder is removed. The file before the last save stays
  beside it as `<slug>.mnemo.bak`.
- **After a crash** the working folder is still there and newer than the file: the next time you
  open the case (with the passphrase) it is picked up and saved.
- **The browser extension and `mnemo push`** reach a locked case only while it is open in the app.
- **Remove lock…** asks the passphrase again and makes it a plain folder.
- **Forget the passphrase and the case is gone.** There is no reset and no back door. Use a short
  sentence (at least 10 characters) and keep it in your password manager.

### Tool library

**+ More tools** under *Run a tool* opens the library: ready-made tools, each with what it
takes, what it finds, the exact command, **who sees the value** when it runs (a website, or
the target itself for active tools), and whether its program is installed here (if not, how to
install it). **Add** puts its button on nodes of those types.

| Tool | Takes | Finds | Who sees the value |
|---|---|---|---|
| theHarvester | Domain | emails, hosts, IPs | search engines and public sources |
| subfinder, amass | Domain | subdomains | public sources |
| crt.sh | Domain | names in TLS certificates | crt.sh |
| dnstwist | Domain | registered look-alike domains | DNS servers |
| urlscan.io | Domain | IPs, URLs, hosts from public scans | urlscan.io |
| httpx | Domain, Host, URL, IP | web server, title, status, technologies | the target |
| Shodan InternetDB | IP | open ports, CVEs, names, without scanning | Shodan |
| IP location | IP | city, country, network, map position | ipinfo.io |
| nmap, traceroute | IP, Host, Domain | ports and services; route | the target |
| PhoneInfoga | Phone | country, carrier, line type | nobody (basic scan) |
| Shodan 🔑 | IP | ports, products, names, CVEs, place | Shodan |
| VirusTotal 🔑 | Domain, IP | engines flagging it, reputation, registrar or network owner | VirusTotal |
| Hunter.io 🔑 | Domain | email addresses and their pattern | Hunter.io |
| Have I Been Pwned 🔑 | Email | breaches it was in | haveibeenpwned.com |
| SecurityTrails 🔑 | Domain | IPs, mail and name servers | SecurityTrails |
| AbuseIPDB 🔑 | IP | abuse score and reports | AbuseIPDB |
| GreyNoise 🔑 | IP | internet scanner or known service | GreyNoise |

🔑: needs your own API key (see below).

crt.sh, urlscan.io, Shodan InternetDB and IP location need only `curl`. When another program
has the same name (Python's `httpx`), the library says so and the button stays off. If you
changed a file the library also has, it is left alone; **Replace** keeps yours as `.toml.old`.

### API keys

Tools marked 🔑 use your own key. Click **Mnemosyne** at the top left, then **Keys**: paste a
key, and it goes to the system's key store (KWallet, GNOME Keyring or KeePassXC on Linux, the
Keychain on macOS, Credential Manager on Windows). It is never written to a file, a case or
an export, and the app shows only its last four characters. There is no Mnemosyne server: a key
goes only to its own service, when a tool that needs it runs, and the tool library says which
key each tool needs. On Linux, a Secret Service must be running (KDE and GNOME have one).

For web APIs the key reaches `curl` on its input, never on the command line, and the saved
command shows `{key:shodan}` in its place. Your own tools can use keys the same way:

```toml
name = "My API"
takes = ["Domain"]
output = "json-fields"
fields = ["score = data.score"]
nodes = { "data.hosts.*.name" = "Host" }

[request]
url = "https://api.example.com/v1/lookup?q={value}"
headers = { "Authorization" = "Bearer {key:my-api}" }
```

or give a script its key in the environment: `env = { MY_API_KEY = "{key:my-api}" }`.
Add the key under **Keys** with *Other key name*. A web answer of HTTP 401 or 403 says the key
was refused; `not_found_ok = true` reads HTTP 404 as "nothing found".

### Your own tools

Any command-line tool can get a button. Put one small `.toml` file per tool in
`~/.config/mnemosyne/tools/` (**Open tools folder** in the library):

```toml
name = "nmap"
takes = ["IP", "Host", "Domain"]
command = ["nmap", "-sV", "--top-ports", "100", "-oX", "-", "{value}"]
output = "nmap-xml"
about = "Open ports and service versions"
```

`{value}` is replaced by the node's value and always passed as one argument; nothing goes
through a shell. `output` says how to read the result:

| output | Reads |
|---|---|
| `text` | domains, hosts, IPs, emails, URLs, hashes… picked out of whatever it prints |
| `lines` | your regexes, one `[[lines]]` block each with `pattern` and `type`; the group named `value` is the node, other named groups become fields |
| `json` | Mnemosyne JSON, the same as `mnemo push`: for your own scripts |
| `json-fields` | any JSON: `fields = ["ports", "country = country_name"]` go on the node, `nodes = { hostnames = "Host" }` become new nodes; `*` in a path is every item of a list (`data.emails.*.value`); one JSON line among other output is found |
| `nmap-xml` | `nmap -oX -`: IPs, PTR names, open ports, services, OS guess |

In `command`, `{tools}` is the tools folder, for a script kept next to its `.toml` file. A
`[[lines]]` block with `type = "this"` puts its named groups on the node itself as fields.

Optional: `about`, `install` (how to get the program), `homepage`, `sends` (who sees the value),
`active = true` (it connects to the target: asked before every run), `check` and `check_output` (arguments that make the program name itself, and text its answer
must contain), `file = "*.json"` reads a file the tool writes into its run folder instead of what it
prints; `link = "label"` names the link from the node to what was found (`""` for none).
A new or changed file asks for your OK, showing the full command, before it runs.
The library's files are in [examples/tools](examples/tools), with a Python example
(`my-lookup`) to start your own.

### Sending data from outside: `imports/` and `mnemo push`

Any file dropped into a case's `imports/` folder shows up in the review window within a few
seconds (or the next time the case is opened). The format is recognised from the content:
Sherlock CSV, Holehe CSV, Maigret `--json simple`, SpiderFoot JSON, a Constellation CSV (as
exported here), Mnemosyne JSON, or any text, from which
indicators are picked out. Handled files move to `imports/done/`; unreadable ones to
`imports/failed/` with a `.why.txt`.

`mnemo push` (installed next to `mnemosyne`) writes into that folder for you:

```bash
mnemo push Domain example.org example.net            # nodes by hand
mnemo push Domain example.org --link-to "IP|192.0.2.1" --as "resolves to"
some-command | mnemo push - --from "my script"       # text on stdin
mnemo push report_alice_simple.json                  # a tool's output file
mnemo push --help
```

It sends to the case open in the app last, or to `--case SLUG`. A script can write JSON:
`{"tool": "my script", "nodes": [{"type": "Domain", "value": "example.org"}],
"links": [{"from": "Domain|example.org", "to": "IP|192.0.2.1", "label": "resolves to"}]}`.

### Export

**Export** in the graph toolbar writes into `exports/<time>/` of the case:

- `graph.png` (2× size) and `graph.svg`, with the photos embedded
- `nodes.csv`, `links.csv`, `evidence.csv` (with SHA-256)
- `constellation.csv`: in Constellation, File → Import → From File, Analytic Graph. The columns
  never change, so an import template saved once fits every export.

**Leave out people** drops Person, Email, Username, Account and Phone nodes, and the links and
photos that only touch them, from every file. The folder's `README.txt` says when it was used.

Every photo is hashed (SHA-256), saved once as `shots/<sha256>.<ext>`, and written to the case's
`MANIFEST.csv` with its UTC time. Removing a photo from the board never deletes the file.

### Map

**Map** in the graph toolbar (or `M`) shows nodes and photos on a world map with coastlines,
borders, and country and town names that come with the app, so it works with nothing leaving
the computer. A node gets a place from, best first:

- `lat` and `lon` fields, or one field such as `coordinates` holding `41.0082, 28.9784`;
- a name: a Location node such as *Malatya* or *Kadıköy, İstanbul*, an `address` field, or a
  `city` field (with `region` and `country` if present). Names are matched against a built-in list
  of about 120 000 towns (every town of 5000+ people; for Turkey every district and village too).
  These show with a dashed ring and *≈ the town matched*, since a town is not an exact spot;
- with **Country guesses** ticked, a `country` field alone (as whois gives for an IP).

Photos with GPS data in the file show as thumbnails: drop the file on the board, since a
picture pasted from the clipboard has none.

The search box finds towns as you type, offline. **Search online** sends the text to
OpenStreetMap (nominatim.openstreetmap.org) to find a street or building. Pick a result, then
**Put <node> here** or **Add as Location node**; the source is written in a `location source`
field. **Place** sets a selected node by clicking the map. `Ctrl+Z` undoes either.

**Street map** shows OpenStreetMap's map instead of the built-in one; openstreetmap.org then sees
the area you look at. Mnemosyne remembers the choice. For IP addresses, **IP location** in the
tool library asks ipinfo.io and adds the fields (it sends the IP there).

Town names: [GeoNames](https://www.geonames.org) (CC BY 4.0), rebuilt with
`scripts/make-places.py`. Borders: Natural Earth (public domain).

### Web capture

Select a URL, Domain or Host node and press **Capture page**. The page opens in its own private
window (no cookies kept, no access to the app). Close banners or log in there if needed, then
press **Capture** on the board. Mnemosyne keeps:

- a picture of the whole page (just the visible part if the page is too long for one picture),
  pinned to the node and listed in `MANIFEST.csv` with its SHA-256;
- `captures/<time>-<host>/page.html`, the page as the browser built it;
- `captures/<time>-<host>/capture.json` with the final URL, title, UTC time and both hashes.

The page is loaded from your own connection, so the site sees your IP. Two optional boxes use
archive.org: **Look up a copy** sends the address there and records the newest copy;
**Ask archive.org to save it now** makes a public copy. Both are off until you tick them.
Capture works on Linux for now.

## Tests

```bash
cd src-tauri && cargo test      # parsers, import, export, inbox, push
npm run check                   # Svelte and TypeScript
npm test                        # graph analysis, timeline, map places
```

`scripts/drive.sh` clicks and types in the real window for UI checks on Hyprland (needs
ydotool, wtype, grim).

## Licence

Mnemosyne is MIT licensed. **Mnemosyne → Third-party licences** lists every library and data
set built into it, with its licence text; `npm run build` writes that list
(`scripts/licenses.mjs`) from `cargo metadata` and `node_modules`, so it always matches the build.
All of them are permissive (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 used unchanged…); where a
package offers a choice that includes the GPL, Mnemosyne takes the permissive one. The SVG export
is Mnemosyne's own code (`src/lib/svg.ts`).
The tools Mnemosyne runs (Sherlock, SpiderFoot, nmap…) are not part of it: you install them
yourself and they keep their own licences.

## Case folder

```
<root>/<slug>/mnemosyne.db   SQLite: nodes, links, sources, photos, notes
<root>/<slug>/shots/         original screenshots
<root>/<slug>/imports/       inbox: files dropped here (or by mnemo push, or the browser extension) go to the review window
<root>/<slug>/exports/       one folder per export
<root>/<slug>/captures/      one folder per web capture: page.html, capture.json
<root>/<slug>/runs/          one folder per tool run: command.txt, stdout.txt, stderr.txt, the tool's report
<root>/<slug>/MANIFEST.csv   file,sha256,source_url,archive_url,captured_at_utc,captured_by,note
<root>/<slug>.mnemo          a locked case: the same folder, encrypted (age, passphrase)
```

---

## Türkçe özet
Mnemosyne bir dedektif masası: ortada grafik, solda vaka bilgisi, sağda ekran görüntüleri ve notlar. `./install.sh` derleyip kullanıcıya kurar (sudo gerekmez, menüde görünür). Hyprland dahil her Wayland ve X11 masaüstünde çalışır. Hyprland'de saydamlık istemiyorsan yukarıdaki pencere kuralını ekle. Fotoğraflar SHA-256 ile saklanır ve `MANIFEST.csv`'ye yazılır; panodan kaldırmak dosyayı silmez. Bir düğüm seçip soldaki **Run a tool** ile dig, whois, Sherlock, Maigret, Holehe veya SpiderFoot çalıştırılır; sonuç önce bir onay penceresine gelir. Shodan, VirusTotal, Hunter, HIBP, SecurityTrails, AbuseIPDB ve GreyNoise kendi API anahtarınla çalışır: sol üstte **Mnemosyne → Keys**'e anahtarı yapıştır; sistemin anahtar kasasına (KWallet, GNOME Keyring, Keychain, Credential Manager) gider, dosyaya, vakaya ve dışa aktarıma hiç yazılmaz, yalnızca kendi servisine gider. Araç düğmeleri düğüm panelinin en üstündedir; hedefe doğrudan bağlanan araçlar (nmap, traceroute, httpx) her seferinde sorar. Bir düğüm bir web sayfasını gösteriyorsa **Open in browser** altında listelenir; ilk tıklamada hangi tarayıcının (Firefox, Tor Browser, Mullvad, Brave, Chromium…) ve gizli pencerenin kullanılacağı sorulur, sol üstteki addan değiştirilir. **+ More tools** araç kütüphanesini açar: theHarvester, subfinder, amass, crt.sh, dnstwist, urlscan.io, httpx, Shodan InternetDB, IP location, nmap, traceroute ve PhoneInfoga. Her birinde komut, kurulu olup olmadığı, nasıl kurulacağı ve değeri kimin göreceği yazar; **Add** düğmesini ekler. Alttaki terminalde (`Ctrl+J`) istediğin komutu çalıştırıp çıktıyı seçerek **Send to graph** ile aynı pencereye aktarabilirsin. Her çalıştırmanın dosyaları `runs/` altında kalır. Grafik araç çubuğundaki **Export** PNG, SVG, CSV tabloları ve Constellation CSV'sini `exports/` altına yazar; **Leave out people** kişi düğümlerini dışarıda bırakır. Dışarıdan veri için dosyayı vakanın `imports/` klasörüne bırak ya da `mnemo push` kullan (`mnemo push --help`). URL, Domain ya da Host düğümünde **Capture page** sayfayı ayrı, gizli bir pencerede açar; **Capture** tam sayfa görüntüsünü, HTML'yi, adresi, saati ve SHA-256 değerlerini vakaya kaydeder. archive.org kutuları isteğe bağlıdır ve varsayılan olarak kapalıdır. Alttaki **Timeline** sekmesi tarihli bağlantıları, alanlardaki tarihleri ve kanıtları zaman sırasıyla listeler; bir olaya tıklamak düğümlerini grafikte gösterir. **Map** (`M`) düğümleri dünya haritasında gösterir: `lat`/`lon` alanları, "Malatya" ya da "Kadıköy, İstanbul" gibi Location düğümleri, `address` ve `city` alanları uygulamanın içindeki 120 bin yerlik listeyle (Türkiye'nin tüm ilçe ve köyleri dahil) internetsiz eşleşir. Arama kutusu kasabaları anında bulur; **Search online** sokak ve bina için metni OpenStreetMap'e gönderir. **Street map** gerçek sokak haritasını açar. Windows (.msi/.exe) ve macOS (.dmg) paketleri de Releases'ta; imzasız oldukları için ilk açılışta sistem bir kez sorar. Tarayıcı eklentisi: sol üstte **Mnemosyne → Browser extension → Set up**, sonra tarayıcıda yükle (Chromium: `chrome://extensions` → Developer mode → Load unpacked; Firefox: `about:debugging` → Load Temporary Add-on, kalıcı olması için `scripts/firefox-package.sh` ile paketleyip addons.mozilla.org'da "On your own" olarak imzalat, adımlar `extension/README.md`'de). Bir profil sayfasında eklentiyi aç (`Alt+Shift+M`), vakayı ve düğümü seç, **Read this page**: vakanın bildikleri sayfada nerede geçiyor, yeni e-posta, telefon, başka sitelerdeki hesaplar, cüzdan ve IP'ler listelenir; seçtiklerin sayfanın ekran görüntüsüyle birlikte onay penceresine gelir, görüntü düğüme iğnelenir. Eklenti yalnızca tıkladığın sekmeyi okur ve yalnızca bu bilgisayardaki Mnemosyne ile konuşur; port açılmaz. Flatpak tarayıcılarda çalışmaz. Alttaki **Leads** sekmesi vakada eksik kalanları kurallarla listeler: başka sitelerde aranmamış kullanıcı adı, kontrol edilmemiş e-posta, e-postanın içindeki kullanıcı adı, birbirine bağlı olmayan profillerde aynı avatar veya ad, araçların bulup senin hiç açmadığın profiller, bağlantısız düğümler. Her birinin tek bir düğmesi var (aracı çalıştır, düğümü ekle, bağla, ziyaret listesine ekle); kendi kendine hiçbir şey çalışmaz. Sağdaki ziyaret listesindeki sayfaları **Open next** ile seçtiğin tarayıcıda sırayla açarsın; eklentiyle gönderilen sayfa listeden düşer. Crawler yoktur. Grafik araç çubuğundaki **Report**, vakanın ya da seçili düğümlerin raporunu tek bir HTML sayfası olarak `exports/` altına yazar. Sayfada en üstte senin bulguların, ardından graf, düğümler ve kaynakları, bağlantılar, SHA-256 değerleriyle kanıtlar ve zaman çizelgesi bulunur. Sayfa internetten hiçbir şey yüklemez; PDF için tarayıcıda yazdır. Diskin şifreli değilse sol paneldeki **Lock this case…** vakayı parolayla açılan tek bir şifreli dosyaya (`<slug>.mnemo`, age) çevirir. Açıkken vaka yalnızca senin okuyabildiğin geçici bir klasörde durur (Linux'ta bellekte). Değişiklikler dakikada bir ve pencere kapanırken şifreli dosyaya yazılır. Uygulama çökerse vakayı bir sonraki açışında değişiklikler kurtarılır. Parolayı unutursan vaka geri gelmez. Sol üstteki **Mnemosyne** adına tıklayıp **Check for updates** ile yeni sürüm olup olmadığına bakılır; sen basmadıkça hiçbir şey sorulmaz. Sürüm paketinden kurulduysa (AppImage, Windows kurulumu, macOS uygulaması) **Install and restart** yeni sürümü indirir, imzasını kontrol eder ve kurar.
