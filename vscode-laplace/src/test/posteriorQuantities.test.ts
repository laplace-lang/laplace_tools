// laplace 0.6's `posterior quantities` block: snippets. Grammar output is
// covered by grammar-tests/posterior.test.laplace and
// grammar-tests/posterior-macro.test.laplacelib.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(__dirname, "..", "..");
type Snippets = Record<string, { prefix: string | string[]; body: string[] }>;
const read = (p: string) => JSON.parse(readFileSync(join(root, p), "utf8")) as Snippets;

test("a .laplace file has a posterior quantities snippet that uses @lp", () => {
  const s = read("snippets/laplace.json")["posterior quantities"];
  assert.ok(s);
  assert.equal(s.body[0], "posterior quantities {");
  assert.ok(s.body.some((line) => line.includes("@lp")));
});

test("a .laplacelib file has a macro snippet targeting posterior quantities", () => {
  const s = read("snippets/laplacelib.json")["posterior quantities macro"];
  assert.ok(s);
  assert.match(s.body[0], /: stmt in posterior quantities \{$/);
});
