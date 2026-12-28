// Runs inside the page (injected on click, nothing runs on pages by itself). Self-contained:
// the browser copies this one function into the page, so it may use nothing from outside.
// It only reads; it changes nothing and sends nothing anywhere.
function readPage(known) {
  const text = (document.body ? document.body.innerText : "").slice(0, 3000000);
  const lower = text.toLowerCase();
  const items = new Map();
  const snippet = (i, len) => text.slice(Math.max(0, i - 50), i + len + 50).replace(/\s+/g, " ").trim();
  const add = (type, value, where, attrs = {}) => {
    value = String(value).trim();
    if (!value || value.length > 300) return;
    const k = type + "|" + value.toLowerCase();
    const cur = items.get(k);
    if (cur) cur.count++;
    else items.set(k, { type, value, where: where || "", attrs, count: 1 });
  };
  const inText = (re, type, fix = (v) => v) => {
    for (const m of text.matchAll(re)) add(type, fix(m[0]), snippet(m.index, m[0].length));
  };

  // Emails and phones: written on the page, or in mailto:/tel: links.
  inText(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,24}/g, "Email", (v) => v.toLowerCase());
  inText(/(?:\+|\b00)\d[\d\s().-]{7,18}\d/g, "Phone", (v) => {
    const d = v.replace(/[^\d+]/g, "").replace(/^00/, "+");
    return d.replace(/\D/g, "").length >= 9 && d.replace(/\D/g, "").length <= 15 ? d : "";
  });
  // Wallets and IPs.
  inText(/\bbc1[a-z0-9]{25,60}\b/g, "Wallet");
  inText(/\b0x[a-fA-F0-9]{40}\b/g, "Wallet");
  inText(/\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b/g, "IP");

  // Profiles on well-known sites, from the links on the page and the page itself.
  const SITES = [
    ["GitHub", /^https?:\/\/(?:www\.)?github\.com\/([A-Za-z0-9-]{1,39})\/?(?:[?#].*)?$/, "https://github.com/", ["features", "about", "login", "join", "pricing", "topics", "orgs", "sponsors", "settings", "marketplace", "explore", "security", "enterprise", "site"]],
    ["GitLab", /^https?:\/\/(?:www\.)?gitlab\.com\/([A-Za-z0-9_.-]+)\/?(?:[?#].*)?$/, "https://gitlab.com/", ["explore", "users", "help", "dashboard"]],
    ["X", /^https?:\/\/(?:www\.|mobile\.)?(?:x|twitter)\.com\/([A-Za-z0-9_]{1,15})\/?(?:[?#].*)?$/, "https://x.com/", ["share", "intent", "home", "i", "search", "hashtag", "explore", "settings", "login", "tos", "privacy"]],
    ["Instagram", /^https?:\/\/(?:www\.)?instagram\.com\/([A-Za-z0-9_.]{1,30})\/?(?:[?#].*)?$/, "https://www.instagram.com/", ["p", "reel", "reels", "explore", "accounts", "stories", "about", "legal"]],
    ["Facebook", /^https?:\/\/(?:www\.|m\.)?facebook\.com\/([A-Za-z0-9.]{3,50})\/?(?:[?#].*)?$/, "https://www.facebook.com/", ["sharer", "share", "dialog", "pages", "groups", "events", "watch", "login", "policies", "help", "profile.php"]],
    ["LinkedIn", /^https?:\/\/(?:[a-z]{2,3}\.)?linkedin\.com\/in\/([^/?#]+)\/?/, "https://www.linkedin.com/in/", []],
    ["Telegram", /^https?:\/\/(?:t\.me|telegram\.me)\/([A-Za-z0-9_]{4,32})\/?(?:[?#].*)?$/, "https://t.me/", ["share", "joinchat", "addstickers", "proxy"]],
    ["TikTok", /^https?:\/\/(?:www\.)?tiktok\.com\/@([A-Za-z0-9_.]{2,24})\/?(?:[?#].*)?$/, "https://www.tiktok.com/@", []],
    ["YouTube", /^https?:\/\/(?:www\.)?youtube\.com\/@([A-Za-z0-9_.-]{3,30})\/?(?:[?#].*)?$/, "https://www.youtube.com/@", []],
    ["Reddit", /^https?:\/\/(?:www\.|old\.)?reddit\.com\/(?:u|user)\/([A-Za-z0-9_-]{3,20})\/?(?:[?#].*)?$/, "https://www.reddit.com/user/", []],
    ["Medium", /^https?:\/\/(?:www\.)?medium\.com\/@([A-Za-z0-9_.-]+)\/?(?:[?#].*)?$/, "https://medium.com/@", []],
    ["Twitch", /^https?:\/\/(?:www\.)?twitch\.tv\/([A-Za-z0-9_]{3,25})\/?(?:[?#].*)?$/, "https://www.twitch.tv/", ["directory", "p", "settings"]],
    ["Keybase", /^https?:\/\/keybase\.io\/([A-Za-z0-9_]+)\/?(?:[?#].*)?$/, "https://keybase.io/", ["docs", "blog"]],
    ["Steam", /^https?:\/\/steamcommunity\.com\/id\/([^/?#]+)\/?/, "https://steamcommunity.com/id/", []],
    ["SoundCloud", /^https?:\/\/(?:www\.)?soundcloud\.com\/([A-Za-z0-9_-]+)\/?(?:[?#].*)?$/, "https://soundcloud.com/", ["discover", "upload", "pages", "terms-of-use"]],
    ["VK", /^https?:\/\/(?:www\.)?vk\.com\/([A-Za-z0-9_.]{3,32})\/?(?:[?#].*)?$/, "https://vk.com/", ["share.php", "feed", "login"]],
    ["Pinterest", /^https?:\/\/(?:[a-z]{2}\.|www\.)?pinterest\.[a-z.]+\/([A-Za-z0-9_]{3,30})\/?(?:[?#].*)?$/, "https://www.pinterest.com/", ["pin", "search", "ideas", "today"]],
    ["Mastodon", /^https?:\/\/([a-z0-9.-]+\.[a-z]{2,})\/@([A-Za-z0-9_]{1,30})\/?$/, null, []],
  ];
  const profile = (href, where) => {
    for (const [site, re, base, skip] of SITES) {
      const m = href.match(re);
      if (!m) continue;
      if (site === "Mastodon") {
        if (/(youtube|tiktok|medium)\.com$/.test(m[1])) continue;
        add("Account", `https://${m[1]}/@${m[2]}`, where, { site: `Mastodon (${m[1]})`, username: m[2] });
        return;
      }
      if (skip.includes(m[1].toLowerCase())) return;
      add("Account", base + m[1], where, { site, username: m[1] });
      return;
    }
  };
  profile(location.href.split("#")[0], "this page");
  for (const a of document.querySelectorAll("a[href]")) {
    const href = a.href || "";
    const where = (a.innerText || a.title || "").replace(/\s+/g, " ").trim().slice(0, 80) || href;
    if (href.startsWith("mailto:")) add("Email", decodeURIComponent(href.slice(7).split("?")[0]).toLowerCase(), "mailto link: " + where);
    else if (href.startsWith("tel:")) add("Phone", decodeURIComponent(href.slice(4)).replace(/[^\d+]/g, ""), "tel link: " + where);
    else if (/^https?:/.test(href)) profile(href, "link: " + where);
  }

  // What the page says about itself.
  const meta = {};
  const pick = (sel, name) => {
    const v = document.querySelector(sel)?.getAttribute("content")?.trim();
    if (v) meta[name] = v.slice(0, 500);
  };
  pick('meta[property="og:title"]', "og_title");
  pick('meta[property="og:description"]', "description");
  pick('meta[name="description"]', "description");
  pick('meta[property="og:site_name"]', "site_name");
  pick('meta[property="og:image"]', "image");
  pick('meta[property="profile:username"]', "profile_username");
  pick('meta[name="author"]', "author");
  const h1 = document.querySelector("h1")?.innerText?.trim();
  if (h1) meta.heading = h1.slice(0, 200);

  // Where what the case already knows shows up on this page.
  const matches = [];
  const hrefs = [...document.querySelectorAll("a[href]")].map((a) => a.href.toLowerCase()).join("\n");
  for (const k of new Set(known.map((v) => String(v).toLowerCase().trim()).filter((v) => v.length >= 3))) {
    let n = 0, i = -1, first = -1;
    while ((i = lower.indexOf(k, i + 1)) !== -1 && n < 999) { if (first < 0) first = i; n++; }
    const inLinks = hrefs.split(k).length - 1;
    if (n || inLinks) matches.push({ value: k, count: n + inLinks, where: first >= 0 ? snippet(first, k.length) : "in a link" });
  }

  const list = [...items.values()].filter((x) => x.value).slice(0, 400);
  return { url: location.href.split("#")[0], title: document.title, meta, items: list, matches };
}
