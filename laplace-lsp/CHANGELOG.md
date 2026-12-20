# Changelog

## Unreleased (for laplace 0.7)

Builds only against laplace 0.7: the pinned tag in `Cargo.toml` moves to
`v0.7.0` once that exists.

### Added

- **Signature help in `.laplace`, `.laplacelib` and `.laplacetest`**: the
  function's definition line with the current parameter marked, and its
  docs, while the call is still being typed. For the file's own functions,
  `pkg::func`, `y ~ f(...)` and the test assertions. Not for Stan's
  built-ins, whose parameters laplace has no names for.
- Hover and go-to-definition for a file's own functions (it was only
  `pkg::func`). In a library, its other files' functions count as its own.
- Lapis files: the same three, and completion after `pkg::`, for the
  file's own functions, its package's and its imports'; and for the
  function a sampler's target names.
- `.lapis` files (`.lapkernel`, the name before laplace 0.7, still works)
  and the 0.7 language, as the compiler checks it.

### Fixed

- Parameter-name hints disappeared while a call still missed arguments;
  the ones already written now keep theirs. In a Lapis file, a file's own
  functions lost their hints whenever the file did not parse, and the
  functions in a kernel's own `functions { }` never had any.
- A path dependency was reported as "locked but not installed", although
  it builds, and had no completion or go-to-definition. Definitions open
  in the dependency's own directory.
- After a `|`, a kernel call's signature help marked the wrong argument.

## 0.3.0 (unreleased)

Built against laplace **v0.6.0** (posterior quantities; v0.5.0 added the
JAX backend).

### Added: posterior quantities (laplace 0.6)

- Diagnostics (`code: posterior-quantities`): the compiler's own placement
  check (`posterior::check`, which `codegen` alone does not run) and stage 2
  construction (`posterior::split_stages`), so a block that is not last,
  `@lp` outside it, or a name the block may not declare is flagged where it
  is written. A `.laplacelib` with the block at top level gets the
  forbidden-block diagnostic, and `@lp` where it cannot end up in the
  block the library-item one.
- `stanc` runs on stage 1 (the model without the block) and on stage 2
  (the block as its own program). Stage 2's messages are kept only when
  they are about the block, mapped through stage 2's line map: exact
  columns on a line copied unchanged, the whole line on a rewritten one,
  the block's header for a line laplace generated. Stage 2 used to be part
  of what `stanc` saw, a syntax error on every model with the block.
- Semantic tokens: what the block declares is coloured as a generated
  quantity (an output of the model). Completion offers
  `posterior quantities` in `.laplace` files.

### Changed: laplace 0.6

- New compiler errors placed: a template or macro called like a function
  (on the call), a `@use` / `@expand` line that does not parse (on it).
- Tests follow laplace 0.6's sampler language: the built-in kernels `demc`
  and `demcz`, the clearer missing-`;` message, a kernel reading
  `shared_archive` without an archive is an error, and `rwm()` warns
  without `adapt` or a step size.

### Added: parameter-name inlay hints

- `textDocument/inlayHint`: the parameter's name before each argument, as
  rust-analyzer shows them. In `.lapkernel` files for the built-ins (their
  registry signatures carry the names), the population and batch context
  functions, and the file's and package's shared functions (which replace
  a built-in of the same name). In a `.lapsampler` for the function a
  target line names, from the local file (`./model.lapkernel::f`) or the
  imported kernel or model package (`pkg::f`). In `.laplace`,
  `.laplacelib` and `.laplacetest` for the file's own functions (also
  `y ~ f(...)` for `f_lpdf` / `f_lpmf`, without the variate) and for
  `pkg::func` (from the docs sidecar, as hover). Stan's built-ins get none.
- Rust-analyzer's rules for leaving one out: the argument is the
  parameter's name, or contains it as a `_` part (`prior_sigma`); the
  parameter is one letter or starts with `_`; a one-parameter function
  named after its parameter. Beyond rust-analyzer: also when the parameter
  is the argument's name with a part added (`move(q)` for `q_new`). Where
  overloads with the same number of arguments disagree, no hint.
- Each hint carries `data.literal` (the argument is a number,
  `true`/`false` or a string), which the extension's `literals` setting
  uses.

### Added: the JAX backend (laplace 0.5)

- Kernels: the header `kernel <name> [: jax[(float32)]] [uses population |
  batches]` is read as one, even split over lines; hovering the marker or
  `uses batches` shows laplace's doc for them. In a `uses batches` kernel
  the batch context (`log_density_grad_batch`, `data_size`, `batch_size`)
  is completed, hovered and given signature help; not in tuning defaults,
  and not in other kernels. `array[<= N]` hovers as an array type.
- Samplers: hover on `target` and its parts (`data`, `batch`,
  `parameters`, `log_density`, `log_prior`, `log_likelihood`), and
  completion of the parts not yet written, at the start of a statement.
  `sgld` and `sghmc` are in the kernel index (completion, hover, settings),
  and go-to-definition opens their `.lapkernel` source, written read-only
  under the cache like the Rust built-ins'.
- The doc text, the target parts and the JAX kernels come from laplace's
  editor API (`target_parts`, `JAX_MARKER_DOC`, `BATCHES_DOC`,
  `library_functions`, and `sgld`/`sghmc` in `kernel_index`).
- A test keeps the `.lapkernel` grammar's built-in list equal to
  laplace's registry.

## 0.2.0 (unreleased)

Built against laplace **v0.4.0** (the release tag).

### Added: library tests (`.laplacetest`, laplace 0.4)

- **Diagnostics are `laplace test --no-run`'s, on the unsaved buffer.** The
  compiler's test-file parser, then the test program built exactly as
  `laplace test` builds it (the package from its directory, dependencies
  from its own `laplace.lock`), then `stanc` on that program when one is
  found, with each error mapped back to its line and column in the test
  file. Generated names in `stanc` messages are shown as written
  (`pkg::func`, not `pkg__func`). Nothing is written to disk and CmdStan
  never runs.
- Errors found: syntax, a reserved `@attribute`, `__` names, an unknown or
  private function, a test name used twice (also across files), an import
  the package does not declare, a dependency that is not pinned or
  installed, and every `stanc` error in a test body. A file outside a
  package's `tests/` directory gets a warning, since `laplace test` never
  runs it; a kernel package's test file too.
- **Completion:** the four assertions, `<package>::` for the package under
  test and every import, and after `<package>::` the package's public
  functions (it is not in any lock).
- **Hover:** an assertion shows its signature and when it passes; a
  package function shows its docs, with a note when it is private.
- **Go-to-definition** on a package function opens the library source.

### Added: unknown `@` words (laplace 0.4)

- An `@word` laplace does not know is flagged on the word, with the
  compiler's help, in `.laplace` and `.laplacelib` files (code
  `unknown-directive`). The server called codegen directly, which does not
  check them, so it used to surface only as a `stanc` error.

### Fixed

- Go-to-definition on `pkg::func` could open the function's own doc
  comment instead of its definition: an `// @example` line calling the
  function matched first. Comments, strings and qualified calls are now
  skipped.

### Added: hover, completion and signature help for the sampler extensions, experimental

All of the text comes from laplace's editor API, as for the rest of the
sampler support.

- **Hover:**
  - the population context values, inside a `uses population` kernel
    only, and `uses population` itself;
  - `@warmup` and `array[]`;
  - every `@adapt` argument (`stat`, `target`, `increases`, `gain`,
    `from`, `factor`), which shows its tag's doc. The doc warns that
    MCLMC is approximate, and `log_density_hessian`'s that a full Hessian
    is for small models;
  - `init`, `optimize` and its arguments, and `metric =`;
  - `population`, `shared_archive` and their settings, with defaults and
    words;
  - the top-level `hessian`.
- **Hover in kernels finds names inside expressions**, such as `q[1]` or
  `a*dim`. Before, an index or an operator right after a name hid it.
- **Completion:**
  - the population context values, offered only inside a
    `uses population` kernel (not in tuning defaults, and never in an
    ordinary kernel, where those names are the user's own);
  - in `@adapt(…, stat = "|`, the statistic names the kernel reports
    with `stat("…")`. `"` is a new trigger character, which `.laplace`
    ignores;
  - the settings and value words of `population { }`,
    `shared_archive { }` and `init { }` (with `optimize(…)` arguments and
    their words), each offered once;
  - the words after the top-level `hessian =`.
- **Signature help** in `.lapkernel`, for every built-in function call:
  all overloads, with the one that fits the arguments active, for
  example `log_density_hessian`, `hessian_vector`, `select` and
  `eigendecompose_sym`. Also for `optimize(…)` in `init { }`.

### Changed: laplace pinned to `b841a1f` (the sampler extensions)

- The checker now knows the sampler extensions, all experimental:
  - dense metrics, Hessian functions and `@adapt(step_size, stat = …)`;
  - `@warmup` state, `array[]` and shared `functions { }`;
  - `@adapt(trajectory_length)`;
  - `init { optimize(…); }` and `hessian = …`;
  - `uses population` kernels and `population { }`.

  Diagnostics, hover and completion of existing names follow it with no
  LSP change.
- Some diagnostics are now **warnings**: an unguarded `@warmup` write, and
  a shared-archive mismatch in `population { }`. They are reported with
  warning severity, not as errors.

### Added: `.lapkernel` and `.lapsampler` files, experimental

- Diagnostics, from `laplace_sampler_syntax::editor`. That's the same code
  as `laplace sampler check`, so the two can't disagree.
- Hover, completion, go-to-definition and signature help. The names and
  docs come from `builtins()`, `combinators()` and `kernel_index()` in the
  same crate.
- Hover on `@adapt` explains warmup adaptation: when it runs, what freezes,
  and both tags. Hover on `step_size`, `metric` or `target_accept` inside
  `@adapt(...)` shows that tag's algorithm and schedule. Hover on `propose`
  and `move` explains the accept rule, the correction term, rejection, and
  how each interacts with `@adapt`.
- Hover on `q`, `lp`, `grad`, `dim`, `metric`, `log_density`,
  `log_density_grad` and `leapfrog` explains each one in full: its scale and
  convention, its cost, and its behaviour under a block.
- Kernels get laplace's new math library (`inv_logit`, `log1p_exp`,
  `log_sum_exp`, `fmax`, `softmax`, ... with hover docs). A kernel function
  with a library function's name shows as the kernel's own function.
- Kernels get laplace's standard library (laplace `05d02d8`): about 120
  more functions under Stan's names, all with hover, completion and
  signature help: trigonometry, rounding, `to_int` and other conversions,
  vector building and reshaping, matrix rows and columns, linear algebra,
  20 random-number generators (`categorical_rng`, `gamma_rng`,
  `multi_normal_cholesky_rng`, ...) and 22 densities. `_lpmf`, `_lcdf` and
  `_lccdf` calls take `y | ...` like `_lpdf`. Elementwise functions show
  their matrix overload.
- Kernels may use `break` and `continue` (laplace `c767226`), acting on the
  innermost loop as in Stan. Either one outside a `for` or `while` is
  marked where it is written; before this, both were reported as an
  unknown name.
- Parameter names inside `block(...)` come from the model's
  `parameters { }` block. The model is a `// model:` comment, else the
  `.laplace` file with the sampler's name, else the only `.laplace` file
  in its directory.

### Changed

- Depends on the `laplace` repo (the `laplace` and `laplace-sampler-syntax`
  crates) by git, pinned to one commit. See `docs/editor/merge-plan.md`
  for moving the pin to the `v0.3.0` tag.
- Completion now also triggers on `(`, `,` and `/`. In `.laplace` files a
  completion triggered by those characters returns nothing, so they behave
  as before.
- `.laplace` and `.laplacelib` behaviour is otherwise unchanged.

## 0.1.0

The `.laplace` / `.laplacelib` server: semantic tokens, completion,
hover, go-to-definition and diagnostics.
