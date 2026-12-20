# Laplace Language Support

Syntax highlighting, semantic coloring, autocomplete, and live diagnostics
for `.laplace` files — a source-to-source preprocessor for
[Stan](https://mc-stan.org/). Works unmodified in both VS Code and
[Positron](https://positron.posit.co/) via Open VSX.

## Features

- **Syntax highlighting** for `.laplace` files, including `library {}`
  blocks, `@laplace` doc comments, and `pkg::func()` namespaced imports.
- **Semantic block-role coloring** — identifiers declared in `data`,
  `parameters`, `transformed parameters`, and `generated quantities` are
  colored distinctly, including at every usage site (e.g. inside `model {}`),
  not just at their declaration.
- **Function-origin coloring** — Stan built-in functions, functions
  imported from a library (`pkg::func`), and functions defined in the
  current file's `functions {}` block are each colored differently.
- **Autocomplete** for library functions after typing `pkg::`.
- **Live diagnostics** for unresolved imports, missing libraries, and
  version conflicts — surfaced as you type/save, without needing to run
  `laplace build` manually.
- **Rendered `//@math` formulas** in hover tooltips. A doc comment's
  `//@math` section is LaTeX; instead of showing it as raw source, the
  extension renders it with MathJax (bundled — no network) and colours it
  for the active theme.
- **Laplace patch-1 syntax** — highlighting, snippets and diagnostics; see
  below.
- **Library tests** (`.laplacetest`, laplace 0.4): highlighting, snippets,
  and the diagnostics `laplace test --no-run` would give, live, including
  `stanc` errors mapped back to the test file; completion, hover and
  go-to-definition for the package under test. See below.
- **Sampler files** (`.lapis`, `.lapsampler`), **experimental**:
  highlighting, snippets, live diagnostics, hover, completion,
  go-to-definition and signature help; see below.
- **Parameter-name hints**, as rust-analyzer shows them:
  `normal_lpdf(y | mu: 0, sigma: 2)`. See below.
- **The JAX backend** (laplace 0.5): `: jax` kernels, `uses batches`,
  array capacities, `target { }` with batched data, `sgld` and `sghmc`.
  See below.
- **Math symbols (optional, off by default)** — show `sigma_obs` as σ with a
  subscript, `sum(x)` as ∑(x), `<=` as ≤, and type them LaTeX-style with
  `\sigma_{obs}`. Display only; see below.

## Patch-1 syntax

The four constructs below are coloured, folded, have snippets, and are
checked as you type by the same compiler code that builds them (it needs the
`laplace` compiler with patch 1, which `laplace-lsp` is built against).

| Construct | Example |
|---|---|
| Visibility | `pub real mean(vector x) { ... }` |
| Functions as arguments | `real apply_twice(real x, func(real) -> real f)` |
| Type placeholder and accessors | `matrix[n, @wait(f).size] out;` |
| Sized return types | `vector[2] to_pair(real x) { ... }` |
| Templates | `pub @template ncp($name: ident, $N: expr) { ... }` — used as `@use pkg::ncp(theta, K);` |
| Statement macros | `pub @macro priors(each $p: ident, $dist: expr) : stmt in model { ... }` — used as `@expand pkg::priors([alpha, beta], normal(0, 1));` |
| Posterior quantities (laplace 0.6) | `posterior quantities { real m = mean(mu); real best = mu[sort_indices_desc(@lp)[1]]; }` — the last block, run once over all the draws; a macro can target it with `: stmt in posterior quantities` |

### Diagnostics

Mistakes in patch-1 syntax are reported where they are written:

| Reported | Where |
|---|---|
| `@use` / `@expand` of a name the package does not define, or did not mark `pub` | on the `@use` / `@expand` line |
| wrong argument count, an argument of the wrong kind, a macro expanded in a block its `in` list does not name | on the `@use` / `@expand` line |
| two expansions declaring the same name | at the top of the file — the compiler names both expansions in the message, but not a line |
| a malformed `@template` or `@macro`, a misplaced `pub`, a macro whose statements cannot go in its target blocks | on the definition, in the `.laplacelib` |
| a higher-order function that cannot be specialized, a bad `@wait(f)` | where the compiler points: the definition, or the call that binds it |
| an identifier containing `__`, which laplace reserves for the names it generates | on the identifier |
| a `posterior quantities` block that is not last, appears twice or has options in its header; `@lp` outside it | on the block, or on the `@lp` |
| a name the block may not declare (the model already has it), a variable of a type it cannot use | on the name |

`stanc` checks the expanded program, so an ordinary Stan mistake is reported
wherever it sits — below a `@use`, inside a model that expands a macro, or
after a template in a library. A model with `posterior quantities` is
checked as the two programs `laplace build` writes: the model without the
block, and the block on its own, where every parameter is an array over the
draws (so `mu + 1` on a `real mu` is reported, on your line). Where `stanc` is not installed, only the
laplace-level checks above run.

### Snippets

| Prefix | File type | Inserts |
|---|---|---|
| `pubfn` | `.laplacelib` | a `pub` function |
| `hof` | `.laplacelib` | a function with a `func(...) -> ...` parameter |
| `template` | `.laplacelib` | a `@template` skeleton with an `ident` and an `expr` placeholder |
| `macro` | `.laplacelib` | a `@macro` skeleton with `each` and `: stmt in model` |
| `use` | `.laplace` | `@use pkg::name(...);` |
| `expand` | `.laplace` | `@expand pkg::name([...], ...);` |
| `posterior` | `.laplace` | a `posterior quantities { }` block using `size(x)` and `@lp` |
| `posterior macro` | `.laplacelib` | a `@macro` with `: stmt in posterior quantities` |

## Library tests

A library's tests live in `tests/*.laplacetest` next to its `laplace.toml`
(laplace 0.4, `laplace test`). In the editor:

| You write | You get |
| --- | --- |
| `test "name" {` | the header highlighted; snippet `test` |
| `expect_near(`, `expect_rel_near(`, `expect_eq(`, `expect_true(` | highlighted, completed, and a hover saying when each passes |
| `mypkg::` | the package's public functions (the package under test is in no lock) |
| a mistake | the diagnostic `laplace test --no-run` would print, at the same place, as you type |

The diagnostics come from the compiler itself: the test program is built
the way `laplace test` builds it and, when a `stanc` is found
(`LAPLACE_STANC`, `stanc` on `PATH`, or the newest `~/.cmdstan`), checked
by it, with errors mapped back to the test file. Running the tests is still
`laplace test`.

## Sampler files (experimental)

> Custom samplers are experimental in `laplace` 0.3.0, and so is their
> editor support: the file formats and these features may change in a minor
> release. They need `laplace-lsp` 0.2.0 or later. An older server leaves
> sampler files with highlighting and snippets only.

`.lapis` (a custom kernel) and `.lapsampler` (which kernel updates which
parameters) are checked as you type, by the same code as
`laplace sampler check`, built into `laplace-lsp`.

- **Kernels**: syntax, types and sizes, unknown names and functions,
  `@adapt` tags, and the rule that every step ends in exactly one
  `propose()` / `move()`.
- **Samplers**: syntax, run settings, built-in kernels and their settings,
  local kernel files (read from disk and checked), library kernels
  (`import` is resolved in the project's `laplace.lock`, the nearest one
  above the file, and in `~/.laplace/packages`), and `adapt()`.
- A kernel file named by a sampler that does not check is reported on its
  path, with each of its own errors linked. Saving a kernel re-checks the
  open sampler files.

Block coverage (every model parameter in exactly one block) needs the
model, so the editor does not check it. Run
`laplace sampler check <file>.lapsampler --model <model>.laplace` for that.

Names are documented where they are used:

| Feature | `.lapis` | `.lapsampler` |
|---|---|---|
| Hover | built-ins (`q`, `grad`, `log_density_grad`, `propose`, ...): signatures, doc, random numbers drawn; `@adapt` tags and their arguments | kernels (what `laplace sampler doc` prints: doc comment, tuning values with `@adapt` tags, `propose`/`move`), combinators, a kernel's settings |
| Completion | built-ins in any block; in `tuning { }` only those a default may use | `block` / `rest`; the model's parameters inside `block(...)`; kernels (built-in, `package::kernel`, local files) and combinators wherever a kernel goes; a kernel's settings inside its parentheses, with defaults |
| Go to definition | your functions, your package's and an import's (`pkg::f`) | the function a target names; a kernel's `.lapis` (a path dependency's own file); a built-in's Rust source, opened read-only |
| Signature help | built-in function calls, with every overload; your functions and an import's | the function a target names; combinators, and kernel calls with each setting's default |

Inside `block(...)`, completion offers the model's parameters that no
other block names yet. A `.lapsampler` doesn't name its model, so the
editor uses, in order:

1. a `// model: ../models/m.laplace` comment in the sampler (relative to it);
2. the `.laplace` file with the same name next to it (`s.laplace` for
   `s.lapsampler`);
3. the only `.laplace` file in its directory.

Only the names written in the model's `parameters { }` block are offered.
The check that every parameter is in exactly one block is still
`laplace sampler check --model`.

### Sampler extensions (experimental)

The extensions in `laplace` 0.3.0 are covered by highlighting, snippets,
diagnostics, hover, completion and signature help. All doc text comes from
laplace itself, so it matches `laplace sampler doc` and the guide.

- **Kernels:**
  - `@warmup` state fields, `array[] T` with `append`, `is_warmup` and
    `iteration`, `stat("name", x)`, `select`, `eigendecompose_sym`,
    `log_density_hessian` and `hessian_vector` have hover, completion and
    signature help (all overloads, the one that fits the arguments first).
  - Hovering any `@adapt` argument (`stat`, `target`, `increases`, `gain`,
    `from`, `factor`) shows its tag's doc, including
    `@adapt(trajectory_length)`.
  - In `@adapt(…, stat = "|")`, completion offers the names the kernel
    reports with `stat("…", …)`. Typing `"` triggers it.
  - **Population kernels** (`kernel <name> uses population { }`): `others`,
    `others_lp`, `n_others`, `shared_archive` and `n_shared_archive` are
    highlighted, hovered and completed only inside such a kernel, and not
    in its tuning defaults. In an ordinary kernel they are your own names.
    Hovering `uses population` lists them.
  - Warnings (an unguarded write to a `@warmup` field, a population kernel
    reading an archive the sampler does not keep) are shown as warnings,
    not errors.
- **Samplers:**
  - `init { optimize(…); metric = …; }`: hover, completion of the
    `optimize` arguments and of each setting's words, signature help on
    `optimize(`.
  - `population { size; adapt; init_jitter; shared_archive { … } }`:
    hover with each setting's default and words; completion offers the
    settings not yet written, then the words (`adapt = shared |
    per_member`).
  - The top-level `hessian = finite-diff | autodiff;`: hover and word
    completion.
- **Snippets:** `kernel-population`, `adapt-stat` and `stat` in kernels;
  `population`, `population-archive` and `init` in samplers.

## Math symbols

An optional display mode, for a model that reads like the maths you wrote on
paper before coding it. Turn it on with **Laplace: Toggle math symbol display**
or the `laplace.symbols.enabled` setting; it is off by default.

**It never changes the file.** Neither the compiler nor `stanc` accepts `σ` in
a name, so the file keeps `sigma_obs` and the editor draws σ<sub>obs</sub> over
it. Turning the setting off shows the file exactly as written, immediately.

| In the file | Shown as |
|---|---|
| `sigma`, `mu`, `theta`, `Sigma`, `Omega` … | σ, μ, θ, Σ, Ω … |
| `sigma_obs`, `theta_raw` | σ<sub>obs</sub>, θ<sub>raw</sub> — everything after the first `_` is the subscript, as LaTeX sets `\sigma_{obs}` |
| `sum(x)`, `prod(x)`, `sqrt(x)`, `pi()` | ∑(x), ∏(x), √(x), π() — the parentheses stay |
| `<=`, `>=`, `!=` | ≤, ≥, ≠ |

Typing works LaTeX-style: type `\` and the suggestions list the commands with
their symbols. `\sigma` inserts `sigma`; `\sigma_{obs}` (or `\sigma_y`) inserts
`sigma_obs` (`sigma_y`); `\leq`, `\geq`, `\neq` insert `<=`, `>=`, `!=`; `\sum`,
`\prod`, `\sqrt` insert the function name; `\pi` inserts `pi()`.

What is left alone: comments and strings (a `//@math` section is LaTeX in its
own right), `pkg::` names, `$placeholders`, and Stan functions that share a
Greek name — `beta(a, b)` and `gamma(a, b)` stay as they are. The line your
cursor is on always shows the real text, so you edit the actual characters.

Limits:

- VS Code has no supported way to hide text, so this uses the usual
  workaround (CSS injected through a decoration). If an editor update breaks
  it you will see the plain names, or both; turn the setting off.
- Column numbers in error messages count the real text, so they will not
  match what you see on a line full of symbols.
- A drawn symbol takes the editor's plain text colour, not the semantic colour
  of a parameter or data variable.
- Search for `sigma`, not `σ`: the file contains the name.

## Requirements

This extension is a thin client — the actual language intelligence comes
from **`laplace-lsp`**, a separate binary that must be available on your
system.

1. Build it from the [laplace_tools](https://github.com/laplace-lang/laplace_tools)
   repo:
   ```bash
   cd laplace-lsp
   cargo build --release
   ```
2. Either:
   - Install it so it's on your `PATH`:
     ```bash
     cargo install --path .
     ```
   - Or point the extension directly at the built binary via the
     `laplace.serverPath` setting (see below) — useful if you don't want
     it globally on `PATH`.

If `laplace-lsp` isn't found, syntax highlighting still works (it's a
static grammar), but semantic coloring, autocomplete, and diagnostics
will not.

For test files (`.laplacetest`) and sampler files (`.lapis`,
`.lapsampler`, experimental) you need `laplace-lsp` 0.2.0 or later. It is
built with the laplace 0.4.0 compiler inside, so it checks exactly what
`laplace` 0.4.0 checks. The checker is built into the server, so it
understands the sampler extensions of `laplace` 0.3.0 whatever `laplace`
CLI you have installed. Running a sampler, and `laplace sampler check
--model`, need the `laplace` 0.3.0 CLI.

### The JAX backend (laplace 0.5)

- **Kernels:** the backend marker `kernel k : jax { }` and
  `: jax(float32)`, `uses batches`, and capacities `array[<= N] T` are
  highlighted, and hovering the marker, `uses batches` or `array[<=` shows
  what they mean. Inside a `uses batches` kernel, `log_density_grad_batch`,
  `data_size` and `batch_size` are highlighted, completed, hovered and
  given signature help, as the population names are in a population
  kernel. Every built-in function laplace has is highlighted as one: the
  list is checked against laplace's own registry, so it cannot fall
  behind again.
- **Samplers:** `target { data { batch(n) { } } parameters { }
  log_density | log_prior | log_likelihood = ...; }` is highlighted, its
  parts are hovered (with what a batch does to the likelihood), and
  completion offers the parts not written yet. `sgld` and `sghmc` are
  offered, hovered and checked like the other built-in kernels, with
  their settings; go-to-definition opens their `.lapis` source.
- **Snippets:** `target` and `target-batched` in samplers; `model` (a
  functions-only file for a target) and `kernel-batches` in kernels.

### Signatures

Inside a call's parentheses, the function's definition line appears with
the parameter you are at marked, and its docs: `real shift(real base, real
amount)`. It works while the call is unfinished, in every Laplace file, for
your own functions and `pkg::func(...)`. Hover and go-to-definition work on
your own functions too. Bring the signature back with Ctrl+Shift+Space.

### Parameter-name hints

Before each argument, the name of the parameter it is passed to, as
rust-analyzer does:

```lapis
real l = normal_lpdf(q | mu: 0, sigma: 2 * s);
```

- **Where:** in `.lapis` files, for the built-ins and your own and your
  package's functions; in a `.lapsampler` target, for the function a
  density line names (`./model.lapis::f(...)` or `pkg::f(...)`); in
  `.laplace`, `.laplacelib` and `.laplacetest` files, for your functions
  (also in a sampling statement, `y ~ my_dist(...)` for `my_dist_lpdf`)
  and for `pkg::func(...)`. Stan's own functions get none: laplace has no
  parameter names for them, and no hint is better than a wrong one.
- A call that still misses arguments shows the names of those written.
- **Left out** where the argument already says it (`mu` for `mu`,
  `prior_sigma` for `sigma`, `q` for `q_new`), for one-letter parameters,
  for a one-parameter function named after its parameter, and where
  overloads disagree on a name.
- `laplace.inlayHints.parameterNames`: `all` (default), `literals` (only
  before numbers, `true`/`false` and strings) or `none`. VS Code's
  `editor.inlayHints.enabled` turns every inlay hint on or off (and
  `onUnlessPressed`: shown while Ctrl+Alt is not held).

## Extension Settings

This extension contributes the following settings:

| Setting                  | Default        | Description                                                                 |
|---------------------------|-----------------|------------------------------------------------------------------------------|
| `laplace.serverPath`      | `laplace-lsp`   | Path to the `laplace-lsp` executable. Defaults to resolving `laplace-lsp` on `PATH`. Set an absolute path if it isn't on `PATH`. |
| `laplace.trace.server`    | `off`           | Trace communication between the editor and `laplace-lsp` (`off` \| `messages` \| `verbose`) — useful for debugging the extension itself, not your `.laplace` code. |
| `laplace.docs.renderMath` | `true`          | Render a doc comment's `//@math` section as a formula in hovers. Set to `false` to see the LaTeX source as written. |
| `laplace.inlayHints.parameterNames` | `all` | Parameter-name hints before arguments: `all`, `literals` (only before literal arguments) or `none`. See [Parameter-name hints](#parameter-name-hints). |
| `laplace.symbols.enabled` | `false`         | Draw math symbols over plain names (σ for `sigma`, ∑ for `sum(`, ≤ for `<=`) and offer `\sigma`-style input. Display only — the file is never changed. See [Math symbols](#math-symbols). |

## Commands

Both are in the Command Palette (`Ctrl+Shift+P`) under **Laplace**, as a
shortcut for the corresponding setting:

| Command | Does |
|---|---|
| `Laplace: Toggle rendering of //@math doc formulas` | flips `laplace.docs.renderMath` |
| `Laplace: Toggle math symbol display (σ for sigma)` | flips `laplace.symbols.enabled` |

They write to the workspace when one is open, so the choice does not leak into
your other projects.

## Known limitations

This is an early release. Not yet supported:

- Full Stan-level type checking (e.g. catching a distribution called with
  a mismatched argument type) — current diagnostics cover laplace-level
  import/library resolution, not Stan semantic correctness.
- Rename, find-references, and call hierarchy.
- Document formatting.
- Distribution-aware completion (argument types/signatures for `normal`,
  `poisson`, etc.).
- Completion, hover and go-to-definition for patch-1 syntax: template and
  macro names are not completed after `@use pkg::` / `@expand pkg::`, and
  `@use` / `@expand` do not jump to the definition. Diagnostics are
  complete; navigation is not there yet.
- `//@math` rendering in completion documentation. `laplace-lsp` puts only
  a function's `@brief` in a completion item, so the hover is currently the
  only place a formula can appear.
- Signature help for Stan's own functions: laplace has no parameter names
  for them.
- Sampler files: overloads are chosen by argument count only (there is no
  type information), so for `select` the first overload is shown and the
  others are a page away.
- Sampler files: block coverage (every model parameter in exactly one
  block) is checked by `laplace sampler check --model`, not the editor.
  Parameter names in `block(...)` come from a guessed model; see
  [Sampler files](#sampler-files-experimental).

## Developing

```bash
npm install
npm test      # tsc --noEmit, then unit tests, then grammar snapshots
npm run package   # produces the .vsix
```

The extension is bundled with esbuild into a single `out/extension.js`, so
`vsce package --no-dependencies` is correct: nothing is resolved from
`node_modules` at runtime. Highlighting is covered by
`vscode-tmgrammar-snap` snapshots under `fixtures/`; regenerate them with
`npm run test:grammar:update` after an intentional grammar change, and read
the diff.

## Related

- [laplace](https://github.com/laplace-lang/laplace) — the compiler/preprocessor itself
- [laplace_tools](https://github.com/laplace-lang/laplace_tools) — this extension's source, including `laplace-lsp`

## License

MIT
