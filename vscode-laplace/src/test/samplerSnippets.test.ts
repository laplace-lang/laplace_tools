// The .lapkernel and .lapsampler snippets, expanded with their default
// placeholders:
//  - the two kernel snippets are byte for byte what `laplace new kernel`
//    writes, so the editor and the CLI scaffold the same file;
//  - every snippet passes `laplace sampler check` (`block` and `adapt` are
//    fragments, so they are checked inside the expanded `sampler`).
// Both need the `laplace` CLI (0.3.0 or later, with laplace-sample). Without
// it on PATH those tests are skipped with a message, unless
// LAPLACE_REQUIRE_CLI=1, which makes a missing CLI a failure (for CI).

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const root = join(__dirname, "..", "..");
type Snippet = { prefix: string[]; body: string[] };
const load = (lang: string) =>
  JSON.parse(readFileSync(join(root, "snippets", `${lang}.json`), "utf8")) as Record<string, Snippet>;
const byPrefix = (lang: string, prefix: string) => {
  const s = Object.values(load(lang)).find((x) => x.prefix.includes(prefix));
  assert.ok(s, `no ${lang} snippet with prefix ${prefix}`);
  return s;
};

/// Expand a snippet body the way VS Code does when every placeholder keeps
/// its default: `${n:default}` becomes its default (and `$n` mirrors the
/// value of placeholder n), `${n|a,b|}` its first choice, `$n`/`${n}` with
/// no default and `$0` become empty, and `\$ \} \\` are literals.
export function expand(body: string[]): string {
  const text = body.join("\n");
  const defaults = new Map<string, string>();
  const placeholder = /\$\{(\d+):((?:\\.|[^}\\])*)\}/g;
  for (const m of text.matchAll(placeholder)) {
    if (!defaults.has(m[1])) defaults.set(m[1], m[2]);
  }
  return text
    .replace(placeholder, (_, _n, d: string) => d)
    .replace(/\$\{(\d+)\|([^,|]*)[^}]*\|\}/g, (_, _n, first: string) => first)
    .replace(/\$\{(\d+)\}|\$(\d+)/g, (_, a?: string, b?: string) => defaults.get(a ?? b ?? "") ?? "")
    .replace(/\\([$}\\])/g, "$1");
}

test("expand: defaults, mirrors, choices, empty tab stops and escapes", () => {
  assert.equal(expand(["a ${1:x} $1 ${1} ${2|p,q|} $3$0 \\$ \\}"]), "a x x x p  $ }");
});

const cli = spawnSync("laplace", ["--version"], { encoding: "utf8" });
const hasCli = cli.status === 0;
const skip = hasCli
  ? false
  : process.env.LAPLACE_REQUIRE_CLI === "1"
    ? false
    : "the `laplace` CLI is not on PATH (set LAPLACE_REQUIRE_CLI=1 to make this a failure)";

function check(file: string): void {
  const r = spawnSync("laplace", ["sampler", "check", file], { encoding: "utf8" });
  assert.equal(r.status, 0, `laplace sampler check ${file} failed:\n${r.stdout}${r.stderr}`);
}

for (const [prefix, kind] of [
  ["kernel", "proposal"],
  ["kernel-direct", "direct"],
] as const) {
  test(`lapkernel \`${prefix}\` is what \`laplace new kernel --kind ${kind}\` writes, and checks`, { skip }, () => {
    const expanded = expand(byPrefix("lapkernel", prefix).body);
    const name = expanded.match(/^kernel (\w+) \{$/m)?.[1];
    assert.ok(name, "the snippet names its kernel");
    const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
    execFileSync("laplace", ["new", "kernel", name, "--kind", kind], { cwd: dir, stdio: "pipe" });
    const scaffolded = readFileSync(join(dir, name, "kernels", `${name}.lapkernel`), "utf8");
    assert.equal(expanded, scaffolded);
    const file = join(dir, `${name}.lapkernel`);
    writeFileSync(file, expanded);
    check(file);
  });
}

test("lapsampler `sampler`, with `block` and `adapt` lines inside it, checks", { skip }, () => {
  const sampler = expand(byPrefix("lapsampler", "sampler").body);
  const block = expand(byPrefix("lapsampler", "block").body);
  const adapt = expand(byPrefix("lapsampler", "adapt").body);
  assert.match(sampler, /^ {4}rest : nuts\(\)$/m);
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));

  const alone = join(dir, "alone.lapsampler");
  writeFileSync(alone, sampler);
  check(alone);

  const lines = `    ${block}\n    block(other) : ${adapt}\n`;
  const combined = join(dir, "combined.lapsampler");
  writeFileSync(combined, sampler.replace(/^ {4}rest : nuts\(\)$/m, `${lines}    rest : nuts()`));
  check(combined);
});

// ---- Extensions (experimental): population kernels, stat adaptation, init.
// These must check with no warning either: a snippet should not start the
// user off with a squiggle.

function checkClean(file: string): void {
  const r = spawnSync("laplace", ["sampler", "check", file], { encoding: "utf8" });
  const out = `${r.stdout}${r.stderr}`;
  assert.equal(r.status, 0, `laplace sampler check ${file} failed:\n${out}`);
  assert.doesNotMatch(out, /^warning:/m, `laplace sampler check ${file} warned:\n${out}`);
}

/// The expanded `sampler` snippet with `rest : <kernel>` as its kernel line
/// and `section` (a snippet body, indented) before `warmup`.
function samplerWith(kernel: string, section: string): string {
  const sampler = expand(byPrefix("lapsampler", "sampler").body);
  const indented = section
    .trimEnd()
    .split("\n")
    .map((l) => (l ? `  ${l}` : l))
    .join("\n");
  return sampler
    .replace(/^ {4}rest : nuts\(\)$/m, `    rest : ${kernel}`)
    .replace(/^ {2}warmup /m, `${indented}\n  warmup `);
}

const populationKernel = () => expand(byPrefix("lapkernel", "kernel-population").body);

test("lapkernel `kernel-population` is a uses population kernel that checks", { skip }, () => {
  const k = populationKernel();
  assert.match(k, /^kernel my_kernel uses population \{$/m);
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  const file = join(dir, "my_kernel.lapkernel");
  writeFileSync(file, k);
  checkClean(file);
});

test("lapsampler `population` runs the population kernel snippet, and checks", { skip }, () => {
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  writeFileSync(join(dir, "my_kernel.lapkernel"), populationKernel());
  const population = expand(byPrefix("lapsampler", "population").body);
  assert.match(population, /size = 32;[\s\S]*adapt = shared;[\s\S]*init_jitter = 0\.1;/);
  const file = join(dir, "pop.lapsampler");
  writeFileSync(file, samplerWith("adapt(./my_kernel.lapkernel)", population));
  checkClean(file);
});

test("lapsampler `population-archive` checks with a kernel that reads shared_archive", { skip }, () => {
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  // DE-MC-Z: the population snippet differencing archive entries instead.
  const demcz = populationKernel()
    .replace(/\bn_others\b/g, "n_shared_archive")
    .replace(/\bothers\b/g, "shared_archive");
  writeFileSync(join(dir, "my_kernel.lapkernel"), demcz);
  const archive = expand(byPrefix("lapsampler", "population-archive").body);
  assert.match(archive, /shared_archive \{[\s\S]*initial = 100;[\s\S]*thin = 10;[\s\S]*max = 1000;/);
  const file = join(dir, "archive.lapsampler");
  writeFileSync(file, samplerWith("adapt(./my_kernel.lapkernel)", archive));
  checkClean(file);
});

test("lapsampler `init` (optimize) checks in the `sampler` snippet", { skip }, () => {
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  const init = expand(byPrefix("lapsampler", "init").body);
  assert.match(init, /optimize\(starts = 4, on_failure = restart\);/);
  const file = join(dir, "init.lapsampler");
  writeFileSync(file, samplerWith("nuts()", init));
  checkClean(file);
});

test("lapkernel `adapt-stat` with a matching `stat` call checks", { skip }, () => {
  const tag = expand(byPrefix("lapkernel", "adapt-stat").body);
  const stat = expand(byPrefix("lapkernel", "stat").body);
  assert.equal(tag, '@adapt(step_size, stat = "my_stat", target = 0.5, increases = false)');
  assert.equal(stat, 'stat("my_stat", value);');
  const kernel = [
    "kernel stat_adapted {",
    "  tuning {",
    `    real<lower=0> eps = 1 ${tag};`,
    "  }",
    "  step {",
    "    vector[dim] q_new = q + eps * std_normal_rng(dim);",
    "    real value = fmin(1, exp(log_density(q_new) - lp));",
    `    ${stat}`,
    "    propose(q_new, 0);",
    "  }",
    "}",
    "",
  ].join("\n");
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  const file = join(dir, "stat_adapted.lapkernel");
  writeFileSync(file, kernel);
  checkClean(file);
});

// ---- laplace 0.5 (JAX backend): targets, batched targets, batch kernels.
// `laplace sampler check` reads target { } only from 0.5 on: with an older
// CLI these are skipped like the others are without one.

const version = hasCli ? (cli.stdout.match(/laplace (\d+)\.(\d+)/) ?? []) : [];
const atLeast05 = Number(version[1]) > 0 || Number(version[2]) >= 5;
const skip05 =
  skip ||
  (atLeast05
    ? false
    : process.env.LAPLACE_REQUIRE_CLI === "1"
      ? false
      : `the \`laplace\` CLI on PATH is older than 0.5 (${cli.stdout.trim()})`);

test("lapsampler `target` with the lapkernel `model` snippet checks", { skip: skip05 }, () => {
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  const model = expand(byPrefix("lapkernel", "model").body);
  const target = expand(byPrefix("lapsampler", "target").body);
  assert.match(target, /log_density = \.\/model\.lapkernel::normal_model\(y, mu, sigma\);/);
  writeFileSync(join(dir, "model.lapkernel"), model);
  checkClean(join(dir, "model.lapkernel"));
  const file = join(dir, "fit.lapsampler");
  writeFileSync(file, samplerWith("mala()", target));
  checkClean(file);
});

test("lapsampler `target-batched` runs sgld and the `kernel-batches` snippet, and checks", { skip: skip05 }, () => {
  const dir = mkdtempSync(join(tmpdir(), "laplace-snippet-"));
  writeFileSync(
    join(dir, "model.lapkernel"),
    [
      "functions {",
      "  real prior(vector beta) { return normal_lpdf(beta | 0, 10); }",
      "  real likelihood(matrix X, vector y, vector beta) { return normal_lpdf(y | X * beta, 1); }",
      "}",
      "",
    ].join("\n"),
  );
  const target = expand(byPrefix("lapsampler", "target-batched").body);
  assert.match(target, /batch\(100\) \{ matrix\[N, D\] X; vector\[N\] y; \}/);
  const kernel = expand(byPrefix("lapkernel", "kernel-batches").body);
  assert.match(kernel, /^kernel my_kernel : jax uses batches \{$/m);
  writeFileSync(join(dir, "my_kernel.lapkernel"), kernel);
  checkClean(join(dir, "my_kernel.lapkernel"));
  for (const k of ["sgld()", "sghmc(noise = 0.05)", "./my_kernel.lapkernel"]) {
    const file = join(dir, "batched.lapsampler");
    writeFileSync(file, samplerWith(k, target));
    checkClean(file);
  }
});
