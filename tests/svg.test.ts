import { test } from "node:test";
import assert from "node:assert/strict";
import { edgePath, graphSvg, wrap, xml, type SvgEdge, type SvgNode } from "../src/lib/svg.ts";

const node = (o: Partial<SvgNode>): SvgNode => ({
  x: 0, y: 0, w: 26, h: 26, shape: "ellipse", fill: "#ffffff", stroke: "#c33", strokeWidth: 2, dashed: false, opacity: 1,
  label: "", labelPos: "below", fontSize: 11, color: "#111", ...o,
});
const edge = (o: Partial<SvgEdge>): SvgEdge => ({
  pts: [{ x: 0, y: 0 }, { x: 100, y: 0 }], color: "#888", width: 1.2, dashed: false, opacity: 1,
  arrow: true, arrowScale: 0.8, label: "", fontSize: 9, labelColor: "#555", mid: { x: 50, y: 0 }, ...o,
});

test("draws nodes, links, labels and arrows inside the box", () => {
  const s = graphSvg({
    box: { x1: -20, y1: -20, x2: 120, y2: 40 },
    nodes: [node({ label: "Mira K" }), node({ x: 100, shape: "rect", dashed: true, label: "example.org" })],
    edges: [edge({ label: "uses" })],
  });
  assert.match(s, /^<\?xml/);
  assert.match(s, /viewBox="-40 -40 180 100"/);
  assert.match(s, /<ellipse cx="0" cy="0" rx="13" ry="13"/);
  assert.match(s, /<rect x="87" y="-13" width="26" height="26" fill="none" stroke="#c33" stroke-width="2" stroke-dasharray="4 3"\/>/);
  assert.match(s, />Mira K<\/text>/);
  assert.match(s, /<path d="M0,0 L100,0"/);
  assert.match(s, /<polygon points="100,0 /); // the arrow's tip is at the target
  assert.match(s, />uses<\/text>/);
  // Links are drawn before nodes, so nodes sit on top.
  assert.ok(s.indexOf("<path") < s.indexOf("<ellipse"));
});

test("escapes text and embeds only data: images", () => {
  const s = graphSvg({
    box: { x1: 0, y1: 0, x2: 10, y2: 10 },
    nodes: [
      node({ label: `<script>alert("x")</script> & co` }),
      node({ shape: "rect", image: "data:image/png;base64,AAAA" }),
      node({ shape: "rect", image: "https://evil.example/pixel.png" }),
    ],
    edges: [],
  });
  assert.ok(!s.includes("<script>"));
  assert.match(s, /&lt;script&gt;alert\(&quot;x&quot;\)&lt;\/script&gt; &amp; co/);
  assert.equal((s.match(/<image /g) ?? []).length, 1);
  assert.ok(!s.includes("evil.example"));
  assert.ok(!/href="http/.test(s));
});

test("curved links go through their control points; labels stay upright", () => {
  assert.equal(edgePath([{ x: 0, y: 0 }, { x: 50, y: 30 }, { x: 100, y: 0 }]), "M0,0 Q50,30 100,0");
  assert.equal(edgePath([{ x: 0, y: 0 }, { x: 20, y: 20 }, { x: 60, y: 20 }, { x: 80, y: 0 }]), "M0,0 Q20,20 40,20 Q60,20 80,0");
  const s = graphSvg({ box: { x1: 0, y1: 0, x2: 1, y2: 1 }, nodes: [], edges: [edge({ pts: [{ x: 100, y: 0 }, { x: 0, y: 0 }], label: "back" })] });
  assert.match(s, /rotate\(0 50 0\)/); // right to left reads left to right, not upside down
});

test("wraps note text", () => {
  assert.deepEqual(wrap("one two three four", 40, 9), ["one two", "three", "four"]);
  assert.deepEqual(wrap("line one\nline two", 200, 9), ["line one", "line two"]);
  assert.equal(xml(`a"b'c`), "a&quot;b&#39;c");
});
