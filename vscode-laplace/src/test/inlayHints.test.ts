import assert from "node:assert/strict";
import { test } from "node:test";

import { filterHints } from "../inlayHints";

const hints = [
  { label: "mu:", data: { literal: true } },
  { label: "sigma:", data: { literal: false } },
  { label: "old:" },
];

test("all keeps every hint, none drops them all", () => {
  assert.deepEqual(filterHints(hints, "all"), hints);
  assert.deepEqual(filterHints(hints, "none"), []);
});

test("literals keeps only hints before a literal argument", () => {
  assert.deepEqual(
    filterHints(hints, "literals").map((h) => h.label),
    ["mu:"],
  );
});
