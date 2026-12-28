// The graph as an SVG drawing, written by us (no plugin). graphSvg() is pure: it gets the shapes
// the graph shows (positions, sizes, colours, labels; read from Cytoscape by fromCy) and writes
// SVG text. Photos are embedded only as data: URLs; nothing in the file loads from anywhere.

import type { Core, EdgeSingular, NodeSingular } from "cytoscape";

export type Pt = { x: number; y: number };

export type SvgNode = {
  x: number; y: number; w: number; h: number;
  shape: "ellipse" | "rect";
  fill: string; stroke: string; strokeWidth: number; dashed: boolean; opacity: number;
  /** A data: URL; anything else is left out. */
  image?: string;
  label: string;
  /** Under the shape (nodes) or inside it, wrapped (notes). */
  labelPos: "below" | "center";
  fontSize: number; color: string;
  wrapWidth?: number;
};

export type SvgEdge = {
  /** Start, the control points (if curved), end. */
  pts: Pt[];
  color: string; width: number; dashed: boolean; opacity: number;
  arrow: boolean; arrowScale: number;
  label: string; fontSize: number; labelColor: string;
  mid: Pt;
};

export type SvgGraph = { nodes: SvgNode[]; edges: SvgEdge[]; box: { x1: number; y1: number; x2: number; y2: number }; bg?: string; pad?: number };

export function xml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

const n = (v: number) => (Math.round(v * 100) / 100).toString();

/** Break text into lines that fit `width` (a guess from the font size: no font metrics here). */
export function wrap(text: string, width: number, fontSize: number): string[] {
  const per = Math.max(4, Math.floor(width / (fontSize * 0.55)));
  const out: string[] = [];
  for (const para of text.split("\n")) {
    let line = "";
    for (const word of para.split(/\s+/).filter(Boolean)) {
      for (let w = word; w; ) {
        const piece = w.length > per ? w.slice(0, per) : w;
        w = w.slice(piece.length);
        if (!line) line = piece;
        else if (line.length + 1 + piece.length <= per) line += " " + piece;
        else { out.push(line); line = piece; }
      }
    }
    out.push(line);
  }
  return out;
}

/** Path data for an edge: a line, or quadratic curves through the control points (as Cytoscape draws "bezier"). */
export function edgePath(pts: Pt[]): string {
  const [a, ...rest] = pts;
  const b = rest.pop()!;
  if (!rest.length) return `M${n(a.x)},${n(a.y)} L${n(b.x)},${n(b.y)}`;
  let d = `M${n(a.x)},${n(a.y)}`;
  for (let i = 0; i < rest.length; i++) {
    const c = rest[i];
    const to = i === rest.length - 1 ? b : { x: (c.x + rest[i + 1].x) / 2, y: (c.y + rest[i + 1].y) / 2 };
    d += ` Q${n(c.x)},${n(c.y)} ${n(to.x)},${n(to.y)}`;
  }
  return d;
}

function arrowHead(e: SvgEdge): string {
  const tip = e.pts[e.pts.length - 1];
  const from = e.pts[e.pts.length - 2];
  const len = Math.hypot(tip.x - from.x, tip.y - from.y) || 1;
  const ux = (tip.x - from.x) / len, uy = (tip.y - from.y) / len;
  const size = Math.max(Math.pow(e.width * 13.37, 0.9), 29) * e.arrowScale; // Cytoscape's arrow size
  const back = 0.3 * size, half = 0.15 * size;
  const bx = tip.x - ux * back, by = tip.y - uy * back;
  const p = [tip, { x: bx - uy * half, y: by + ux * half }, { x: bx + uy * half, y: by - ux * half }];
  return `<polygon points="${p.map((q) => `${n(q.x)},${n(q.y)}`).join(" ")}" fill="${xml(e.color)}"/>`;
}

function edgeSvg(e: SvgEdge): string {
  const op = e.opacity < 1 ? ` opacity="${n(e.opacity)}"` : "";
  let s = `<g${op}><path d="${edgePath(e.pts)}" fill="none" stroke="${xml(e.color)}" stroke-width="${n(e.width)}"${e.dashed ? ` stroke-dasharray="6 4"` : ""}/>`;
  if (e.arrow) s += arrowHead(e);
  if (e.label) {
    // Along the line, never upside down.
    const a = e.pts[0], b = e.pts[e.pts.length - 1];
    let deg = (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI;
    if (deg > 90) deg -= 180;
    if (deg < -90) deg += 180;
    s += `<text x="${n(e.mid.x)}" y="${n(e.mid.y)}" transform="rotate(${n(deg)} ${n(e.mid.x)} ${n(e.mid.y)})" font-size="${n(e.fontSize)}" fill="${xml(e.labelColor)}" text-anchor="middle" dominant-baseline="central" stroke="#ffffff" stroke-width="3" paint-order="stroke">${xml(e.label)}</text>`;
  }
  return s + "</g>";
}

function nodeSvg(v: SvgNode, i: number): string {
  const op = v.opacity < 1 ? ` opacity="${n(v.opacity)}"` : "";
  const stroke = v.strokeWidth > 0 ? ` stroke="${xml(v.stroke)}" stroke-width="${n(v.strokeWidth)}"${v.dashed ? ` stroke-dasharray="4 3"` : ""}` : "";
  const x = v.x - v.w / 2, y = v.y - v.h / 2;
  const shape = v.shape === "ellipse"
    ? (extra: string) => `<ellipse cx="${n(v.x)}" cy="${n(v.y)}" rx="${n(v.w / 2)}" ry="${n(v.h / 2)}"${extra}/>`
    : (extra: string) => `<rect x="${n(x)}" y="${n(y)}" width="${n(v.w)}" height="${n(v.h)}"${extra}/>`;
  let s = `<g${op}>` + shape(` fill="${xml(v.fill)}"`);
  if (v.image?.startsWith("data:image/")) {
    s += `<clipPath id="c${i}">${shape("")}</clipPath><image href="${xml(v.image)}" x="${n(x)}" y="${n(y)}" width="${n(v.w)}" height="${n(v.h)}" preserveAspectRatio="xMidYMid slice" clip-path="url(#c${i})"/>`;
  }
  if (stroke) s += shape(` fill="none"${stroke}`);
  if (v.label) {
    const common = `font-size="${n(v.fontSize)}" fill="${xml(v.color)}" text-anchor="middle"`;
    if (v.labelPos === "below") {
      s += `<text x="${n(v.x)}" y="${n(v.y + v.h / 2 + 4)}" ${common} dominant-baseline="hanging" stroke="#ffffff" stroke-width="3" stroke-opacity="0.85" paint-order="stroke">${xml(v.label)}</text>`;
    } else {
      const lines = wrap(v.label, v.wrapWidth ?? v.w - 8, v.fontSize);
      const lh = v.fontSize * 1.2;
      const top = v.y - ((lines.length - 1) * lh) / 2;
      s += `<text ${common} dominant-baseline="central">` + lines.map((l, k) => `<tspan x="${n(v.x)}" y="${n(top + k * lh)}">${xml(l)}</tspan>`).join("") + "</text>";
    }
  }
  return s + "</g>";
}

export function graphSvg(g: SvgGraph): string {
  const pad = g.pad ?? 20;
  const x = g.box.x1 - pad, y = g.box.y1 - pad;
  const w = Math.max(1, g.box.x2 - g.box.x1 + 2 * pad), h = Math.max(1, g.box.y2 - g.box.y1 + 2 * pad);
  return [
    `<?xml version="1.0" encoding="UTF-8"?>`,
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${n(x)} ${n(y)} ${n(w)} ${n(h)}" width="${n(w)}" height="${n(h)}" font-family="Inter, 'Segoe UI', Helvetica, Arial, sans-serif">`,
    `<rect x="${n(x)}" y="${n(y)}" width="${n(w)}" height="${n(h)}" fill="${xml(g.bg ?? "#ffffff")}"/>`,
    ...g.edges.map(edgeSvg),
    ...g.nodes.map(nodeSvg),
    `</svg>`,
    "",
  ].join("\n");
}

// ---- From the graph on screen ----

const num = (v: unknown, d = 0) => { const f = parseFloat(String(v)); return Number.isFinite(f) ? f : d; };
const label = (el: NodeSingular | EdgeSingular) => String((el as any).pstyle?.("label")?.strValue ?? el.style("label") ?? "");

/** Everything visible in the graph, as drawn now. */
export function fromCy(cy: Core): SvgGraph {
  const nodes = cy.nodes(":visible").toArray().sort((a, b) => num(a.style("z-index")) - num(b.style("z-index"))) as NodeSingular[];
  const edges = cy.edges(":visible").toArray() as EdgeSingular[];
  const bb = cy.elements(":visible").boundingBox({ includeLabels: true } as any);
  return {
    box: { x1: bb.x1, y1: bb.y1, x2: bb.x2, y2: bb.y2 },
    nodes: nodes.map((v): SvgNode => {
      const p = v.position();
      const shape = String(v.style("shape"));
      const img = String(v.data("image") ?? "");
      return {
        x: p.x, y: p.y, w: v.width(), h: v.height(),
        shape: shape === "ellipse" ? "ellipse" : "rect",
        fill: String(v.style("background-color")),
        stroke: String(v.style("border-color")),
        strokeWidth: num(v.style("border-width")),
        dashed: v.style("border-style") === "dashed",
        opacity: (v as any).effectiveOpacity?.() ?? 1,
        image: v.style("background-image") !== "none" && img.startsWith("data:") ? img : undefined,
        label: label(v),
        labelPos: v.style("text-valign") === "center" ? "center" : "below",
        fontSize: num(v.style("font-size"), 11),
        color: String(v.style("color")),
        wrapWidth: v.style("text-wrap") === "wrap" ? num(v.style("text-max-width"), v.width()) : undefined,
      };
    }),
    edges: edges.map((e): SvgEdge => {
      const cps = (e.controlPoints?.() ?? []) as Pt[];
      return {
        pts: [e.sourceEndpoint(), ...(e.style("curve-style") === "straight" ? [] : cps), e.targetEndpoint()],
        color: String(e.style("line-color")),
        width: num(e.style("width"), 1),
        dashed: e.style("line-style") === "dashed",
        opacity: (e as any).effectiveOpacity?.() ?? 1,
        arrow: e.style("target-arrow-shape") !== "none",
        arrowScale: num(e.style("arrow-scale"), 1),
        label: label(e),
        fontSize: num(e.style("font-size"), 9),
        labelColor: String(e.style("color")),
        mid: e.midpoint(),
      };
    }),
  };
}
