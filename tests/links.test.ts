import { test } from "node:test";
import assert from "node:assert/strict";
import { linksOf } from "../src/lib/links.ts";

test("links a node points at", () => {
  assert.deepEqual(linksOf({ type: "Account", value: "https://github.com/ozqurex", attrs: {} }), ["https://github.com/ozqurex"]);
  assert.deepEqual(linksOf({ type: "Domain", value: "example.org", attrs: {} }), ["https://example.org"]);
  assert.deepEqual(
    linksOf({ type: "Person", value: "Ada", attrs: { url: "https://a.example/x), see", notes: "seen at http://b.example/p, and https://a.example/x" } }),
    ["https://a.example/x", "http://b.example/p"],
  );
  assert.deepEqual(linksOf({ type: "Email", value: "a@b.org", attrs: { x: "javascript:alert(1) file:///etc/passwd" } }), []);
});
