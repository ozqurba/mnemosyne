/** Web pages a node points at: its value, a domain's site, and fields holding a URL. */
export function linksOf(e: { type: string; value: string; attrs: Record<string, string> }): string[] {
  const out: string[] = [];
  const add = (u: string) => {
    u = u.trim().replace(/[),.;]+$/, "");
    if (/^https?:\/\/[^\s]+$/i.test(u) && !out.includes(u)) out.push(u);
  };
  add(e.value);
  if ((e.type === "Domain" || e.type === "Host") && /^[a-z0-9.-]+\.[a-z]{2,}$/i.test(e.value)) add(`https://${e.value}`);
  for (const v of Object.values(e.attrs ?? {})) for (const part of String(v).split(/[\s,]+/)) if (/^https?:\/\//i.test(part)) add(part);
  return out.slice(0, 8);
}

