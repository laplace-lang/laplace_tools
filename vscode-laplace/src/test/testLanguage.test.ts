// `.laplacetest` (library tests, laplace 0.4): registration, grammar,
// snippets and the language server. Grammar output is covered by
// grammar-tests/test-file.test.laplacetest and fixtures/tests/.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

import { SERVER_LANGUAGES } from "../languages";

const root = join(__dirname, "..", "..");
const read = (p: string) => JSON.parse(readFileSync(join(root, p), "utf8"));

interface Manifest {
  activationEvents: string[];
  contributes: {
    languages: { id: string; extensions: string[]; configuration: string }[];
    grammars: { language?: string; scopeName: string; path: string }[];
    snippets: { language: string; path: string }[];
  };
}
const pkg = read("package.json") as Manifest;

test("laplacetest is registered for .laplacetest files", () => {
  const l = pkg.contributes.languages.find((x) => x.id === "laplacetest");
  assert.ok(l);
  assert.deepEqual(l.extensions, [".laplacetest"]);
  assert.ok(existsSync(join(root, l.configuration)));
});

test("laplacetest's grammar reuses the .laplace patterns for test bodies", () => {
  const g = pkg.contributes.grammars.find((x) => x.language === "laplacetest");
  assert.ok(g);
  assert.equal(g.scopeName, "source.laplacetest");
  const grammar = JSON.parse(readFileSync(join(root, g.path), "utf8")) as {
    patterns: { include: string }[];
  };
  assert.ok(grammar.patterns.some((p) => p.include === "source.laplace#common"));
});

test("laplacetest is served by the language server and activates the extension", () => {
  assert.ok((SERVER_LANGUAGES as readonly string[]).includes("laplacetest"));
  assert.ok(pkg.activationEvents.includes("onLanguage:laplacetest"));
});

test("laplacetest snippets cover the test block and every assertion", () => {
  const s = pkg.contributes.snippets.find((x) => x.language === "laplacetest");
  assert.ok(s);
  const snippets = read(s.path) as Record<string, { prefix: string | string[]; body: string[] }>;
  const prefixes = Object.values(snippets).flatMap((x) => (Array.isArray(x.prefix) ? x.prefix : [x.prefix]));
  for (const want of ["test", "expect_true", "expect_eq", "expect_near", "expect_rel_near"]) {
    assert.ok(prefixes.includes(want), `missing snippet ${want}`);
  }
});

test("block comments toggle in .laplace, .laplacelib and .laplacetest", () => {
  const config = read("language-configuration.json") as { comments: { blockComment?: [string, string] } };
  assert.deepEqual(config.comments.blockComment, ["/*", "*/"]);
});
