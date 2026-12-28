# Mnemosyne: Plan

> "...a block of wax... the gift of Memory, the mother of the Muses." (Plato, *Theaetetus*)

A desktop detective board. Graph in the middle, my screenshots and notes on the right, case info and tools on the left, a terminal at the bottom. Think Constellation, laid out like a streamer's control panel, white background, black text.

**Status:** v0.1. Every milestone below is done; the table in section 7 says what was not tested.

---

## 1. Decisions

| Topic | Decision |
|---|---|
| Name | Mnemosyne |
| Stack | Tauri 2 desktop app: Rust backend, TypeScript + Svelte frontend (Vite) |
| Graph library | Cytoscape.js (image nodes, compound nodes, many layouts) |
| Terminal | xterm.js in the frontend, a real PTY in Rust (`portable-pty`) |
| Storage | One SQLite file per case (`rusqlite`) |
| Person tools (Sherlock, Holehe, Maigret) | No restrictions in the app |
| Look | Light theme, black text, panels with thin borders. Use before beauty. No Figma pass for v1 |
| Language | Everything in the app is in English |

## 2. Screen layout

```
┌──────────────────────────────────────────────────────────────────────┐
│ Mnemosyne · CASE-02 phishing cluster        search…     22:00 UTC    │
├──────────────┬──────────────────────────────────────┬────────────────┤
│ LEFT         │ CENTRE: graph                        │ RIGHT: board   │
│ Selected     │  nodes + edges                       │ Ctrl+V / drop  │
│  all fields  │  linked photos pinned next to the    │ thumbnails     │
│  sources     │  node they belong to                 │  linked / not  │
│  evidence    │  hover = card with everything        │ sha256 · UTC   │
│ Merge        │                                      │ drag photo →   │
│ Notes        │                                      │ node = link    │
│ Tools        │                                      │                │
├──────────────┴──────────────────────────────────────┴────────────────┤
│ BOTTOM: terminal (tabs) · select text → "Send to graph"              │
└──────────────────────────────────────────────────────────────────────┘
```

Every panel can be collapsed and resized. The bottom terminal folds away.

## 3. Data model (one case = one folder)

```
<cases folder>/<case>/          # ~/Mnemosyne unless set otherwise
  mnemosyne.db                  # SQLite
  shots/<sha256>.png            # original screenshots, never changed
  imports/                      # raw tool outputs (json/csv), kept as they came
  MANIFEST.csv                  # one row per photo: file, sha256, source, UTC time
```

Tables:

| Table | Fields (main ones) |
|---|---|
| `entity` | id, type, value, label, confidence (low/moderate/high), sensitive flag, created_utc |
| `link` | id, from, to, type, label, datetime_utc, confidence |
| `attr` | entity or link id, key, value (free fields) |
| `source` | where a fact came from: tool, command, file, url, time. Every entity and link points to at least one |
| `evidence` | sha256, file, captured_utc, source_url, note |
| `evidence_link` | which evidence belongs to which entity or link, with an optional crop box |
| `note` | text, linked entities, time |
| `run` | every tool run: command, start/end, exit code, output file |

Primary key idea from Constellation: `type + value` is unique, so imports merge by themselves.

Entity types for v1: Domain, Host, IP, Netblock, ASN, URL, Email, Username, Account (site + username), Person, Organisation, Phone, Wallet, Hash, Location, Document, Other.

## 4. Getting data into the graph (the hard part)

Four ways, all ending in the same **import preview**: a list of found entities and links with checkboxes. Nothing goes on the graph without passing that list.

1. **Tool adapters.** The app runs the tool with its machine output flag, then parses the file.

   | Tool | How it runs | What becomes nodes |
   |---|---|---|
   | SpiderFoot | `spiderfoot -s <target> -o json` | event types mapped to node types |
   | Sherlock | `sherlock <user> --csv --folderoutput <imports>` | Username → Account (site, url) |
   | Holehe | `holehe <email> --only-used --csv` | Email → Account (site) |
   | Maigret | `maigret <user> --json simple` | Username → Account, plus extra fields |
   | dig / whois | plain text, parsed | Domain → IP, NS, MX, registrar |

   An adapter is a small Rust module: `command builder` + `parser`. Adding a tool later = adding one file.

2. **Terminal selection.** Any tool, any output. Select text in the terminal, click "Send to graph". A regex extractor finds domains, IPs, URLs, emails, hashes, wallets, phone numbers (like Constellation's "Extract Types From Text"). The source records the command that produced the text.

3. **Inbox folder.** Drop a CSV or JSON into `imports/`. CSV in the same column format as the Constellation converter imports directly; other CSVs ask for a column mapping once and remember it.

4. **Local push command.** `mnemo push Domain example.com --from "my script"` writes into the case's `imports/` folder (the inbox above), so it works even when the app is closed: the review opens next time. My own Python scripts can feed the board this way.

## 5. Screenshots

- Paste with Ctrl+V anywhere in the app, or drag files onto the right panel.
- On arrival: SHA-256, UTC time, saved as `shots/<sha256>.png`, row added to `MANIFEST.csv`. The original is never edited.
- Optional fields: source URL, note.
- Link: drag the thumbnail onto a node or edge (or pick from a list). On the graph, the photo appears as a small card next to that node, with a dashed line. Click it to open it large.
- Crop box: mark a region of the photo as the part that proves this node. Only the crop is shown on the graph; the original stays whole.

## 5b. Notes on the right

The right panel holds two kinds of cards in one stream: **photos** and **notes**.
- "New note" (or `N`) opens a card with a text box. Plain text, Markdown later.
- A note links to nodes the same way as a photo: drag it onto a node. Linked notes appear next to the node on the graph like photos do.
- Pasting text with Ctrl+V into the empty panel makes a note; pasting an image makes a photo.
- Filter: all / photos / notes / not linked.

## 6. Left panel

- **Selected:** every field of the selected node or link, its sources, linked photos, notes. Editable.
- **Hover card on the graph:** the same information, short, without clicking.
- **Merge:** select 2+ nodes, pick which value survives, links and sources move to it. Undo possible.
- **Case:** title, question, timeline of runs and notes.
- **Tools:** buttons for the adapters, with the target filled from the selected node.

## 7. Milestones

Each milestone ends with something I can open and use.

| # | Milestone | Done when | Status |
|---|---|---|---|
| M0 | Toolchain | Rust, Node, WebKitGTK dev packages installed; an empty Tauri window opens | done |
| M1 | Board | Three panels; create/open a case; add, edit, delete nodes and links by hand; saved in SQLite; layouts | done |
| M2 | Evidence | Ctrl+V and drop work; hash, UTC, manifest; link a photo to a node and see it pinned on the graph | done (file-manager drop untested) |
| M3 | Left panel | Detail view, hover card, merge, notes, search | done |
| M4 | Terminal | Tabs with a real shell; select text → import preview → graph | done |
| M5 | Adapters | SpiderFoot, Sherlock, Holehe, Maigret, dig/whois buttons; runs logged | done (Holehe, SpiderFoot: parsers tested, no full live run) |
| M6 | Out | Export graph as PNG/SVG, tables as CSV, Constellation CSV; `mnemo push` | done ("Open folder" untested) |
| M7 | Your tools | A `.toml` file per tool in `~/.config/mnemosyne/tools/`; text, regex lines, JSON and nmap XML outputs; OK before a new file runs | done |
| M8 | Undo | Ctrl+Z / Ctrl+Shift+Z for every change to the board, imports included | done (history ends when the case closes) |
| M9 | Analysis | Shortest path between two nodes, most connected nodes, groups (clusters), filter by type, confidence and date | done |
| M10 | Web capture | From a URL node: screenshot, HTML, time, SHA-256 and an archive.org link saved as evidence | done (Linux) |
| M11 | Timeline | Dated links, evidence and fields in time order; click to jump to the node | done |
| M12 | Map | Nodes with coordinates (photo EXIF, IP geolocation, Location nodes) on a map; tiles only when asked (OPSEC) | done; offline town names and matching, address search |
| M13 | Everywhere | Windows and macOS packages from the release workflow; in-app updates | done (unsigned packages; update check links to the release) |
| M14 | Tool library | More ready tool files (theHarvester, httpx, amass, exiftool…) and a page to add them from the app | done: 12 tools, who sees the value, install hints, same-name check; exiftool left out (it reads files, and photo GPS is read already) |

| M15 | Easier use | Tool buttons near the top; ask before tools that touch the target; open links in a browser you pick (private window) | done |
| M16 | Your own keys | API keys in the system's key store (Secret Service / Keychain / Credential Manager), given to tools as environment variables; VirusTotal, Shodan, Hunter, HaveIBeenPwned, SecurityTrails, IntelX | done: web APIs get the key through curl's input; AbuseIPDB and GreyNoise instead of IntelX (its search takes two calls) |
| M17 | Browser extension | Firefox and Chromium; native messaging, no open port; pick case and node, the page is read for emails, names, profiles, phones…, matched against what the node already has, and sent to the review window with the page as evidence; install from the app | done: one popup, no background script, permissions only activeTab, scripting, nativeMessaging, storage; the host is the app's own binary; fixed Chromium id from a key in the manifest; Firefox needs signing to stay installed |
| M18 | Leads | Rules that point at what was missed (username not searched on other sites, email not checked, same avatar on two accounts…) and a visit list worked through with the extension; no headless crawling | done: 9 rules in `leads.ts` (pure, tested), one action each, put aside per case; visit list in the case database (not in undo), ticked off when the extension sends the page; the host only reads it; runs now leave `run.json` |
| M19 | Case report | PDF/HTML report of chosen nodes, evidence, timeline and sources | done: one HTML page built in `report.ts` (pure, tested, everything escaped, no scripts or remote loads), photos copied after a SHA-256 check, findings kept with the case; PDF by printing |
| M20 | Locked cases | A case as one passphrase-encrypted file, for disks that are not encrypted | done: age (scrypt) over a tar of the case folder; opened into a private working folder (in memory on Linux), saved every minute and on close with a .bak, crash recovery on the next open; the extension and `mnemo push` see it only while open |

Next, optional: AI help with your own key or a local model (case data goes to that provider; off by default).
Parked for later: working on one case with several people; very large graphs (WebGL drawing, folding).

How M4 and M5 work now: every result (a tool run or text sent from the terminal) becomes a
*batch* of candidate nodes and links. The review window shows it; nothing touches the graph
until **Add to graph**. Nodes that are already on the graph get the new fields merged in, and
every node and link records the tool and the exact command as its source. A run's files
(command, stdout, stderr, the tool's own report) stay in `runs/<time>-<tool>-<value>/`.

M1 must be solid before anything else. M2, M4 and M5 can be built in parallel after that (separate files: evidence module, PTY module, adapters folder).

## 8. Setup needs (M0)

- System packages (dnf, needs sudo): `webkit2gtk4.1-devel gtk3-devel librsvg2-devel libappindicator-gtk3-devel` and build tools.
- Rust via `rustup` (user space, no sudo).
- Node LTS (dnf or `fnm` in user space).

## 9. Open points

- `flowsint` is a similar open-source graph tool. Worth a look for ideas on entity types and adapters, not for code.
- Case data lives outside the code folder, so it never ends up in git.

---

## Türkçe özet
Mnemosyne, ortada grafik, sağda ekran görüntüleri, solda bilgi ve araç paneli, altta terminal olan bir dedektif masası. Tauri 2 (Rust + Svelte), Cytoscape.js, xterm.js ve her vaka için bir SQLite dosyası kullanılacak. Fotoğraflar Ctrl+V ile gelir, SHA-256 ve UTC zamanı alınır, manifest'e yazılır; bir düğüme bağlanınca grafikte onun yanında görünür. Veri grafiğe dört yoldan girer: araç adaptörleri (SpiderFoot, Sherlock, Holehe, Maigret, dig/whois), terminalde seçilen metin, `imports/` klasörü ve `mnemo push` komutu. Hepsi önce bir önizleme listesinden geçer. Sıra: M0 kurulum, M1 masa, M2 kanıt, M3 sol panel, M4 terminal, M5 adaptörler, M6 dışa aktarım.
