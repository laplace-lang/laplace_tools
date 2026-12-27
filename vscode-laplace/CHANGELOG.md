# Changelog

## 0.7.0 - 2026-12-27

For laplace 0.7. Needs `laplace-lsp` 0.4.0. The first version on Open VSX
since 0.1.2, so everything below 0.7.0 is new there too.

### Changed: the kernel language is Lapis

- `.lapis` files (language id `lapis`, grammar `source.lapis`), with the
  Laplace icon. `.lapkernel` files open as Lapis too, until laplace 1.0.
  Settings written for the old id, `"[lapkernel]"`, need renaming.
- Snippets write `.lapis` paths, as `laplace new kernel` does.

### Added

- Signature help, hover and go-to-definition for your own functions, and
  signature help for `pkg::func`, in `.laplace`, `.laplacelib` and
  `.laplacetest` files; the same for functions in Lapis files (from the
  server; see its changelog, also for the parameter-name hint fixes).
- Highlighting for laplace 0.7: `library { import pkg }`, `pkg::f` and
  `pub` in Lapis; `A'`, `\`, `%/%`, `.^`, `? :`; `array[N] T`; the
  `batch_*` functions, `ordered_logistic_lpmf`, `dirichlet_lpdf` and
  `lkj_corr_cholesky_lpdf`; and in a sampler's target `simplex`, `ordered`,
  `positive_ordered`, `cholesky_factor_corr`, `offset` and `multiplier`.

## 0.6.0 (not published)

For laplace 0.6 (posterior quantities) and 0.5 (the JAX backend). Needs
`laplace-lsp` 0.3.0.

### Added: posterior quantities (laplace 0.6)

- Highlighting: `posterior quantities { }` as a block, `@lp` (the log
  density of every draw) as a built-in value, and `posterior quantities`
  in a macro's `: stmt in ...` list.
- Completion offers the block in `.laplace` files (not in a
  `.laplacelib`, which may not contain it).
- Diagnostics from the server: a block that is not last, appears twice or
  has options; `@lp` outside it, or in a library where it cannot end up in
  the block; a name the block may not declare. `stanc` checks the model
  without the block and the block as its own program, each on your lines.
- Snippets: `posterior` (`.laplace`) and `posterior macro` (`.laplacelib`).

### Changed: laplace 0.6's sampler language

- `demc` and `demcz` are highlighted as built-in kernels, and `print` as a
  kernel-language built-in. Two fixtures use `adapt(rwm())` and a kernel
  with a dense metric, which laplace 0.6 asks for.

### Changed: the file icon

- The Laplace file icon is a calligraphic `ℒ` (TeX's `\mathcal{L}`, drawn
  as a path, so it looks the same whatever fonts are installed) in the
  same purples, instead of the `λ`, which is Haskell's logo.

### Added: parameter-name hints

- Inlay hints with the parameter's name before each argument, as
  rust-analyzer shows them, in `.lapkernel`, `.lapsampler` targets,
  `.laplace`, `.laplacelib` and `.laplacetest` files (from the server).
  Left out where the argument already says it, for one-letter parameters,
  and where overloads disagree.
- Setting `laplace.inlayHints.parameterNames`: `all` (default), `literals`
  or `none`. Changing it updates the open editors at once.

### Added: the JAX backend (laplace 0.5)

- Highlighting: `kernel k : jax { }`, `: jax(float32)`, `uses batches`
  (with the batch context names inside such a kernel only), capacities
  `array[<= N] T`; in samplers, `target { }` with `data { batch(n) { } }`,
  `parameters { }` and the `log_density` / `log_prior` / `log_likelihood`
  lines, and `sgld` / `sghmc` as built-in kernels.
- Every built-in function of the kernel language is now highlighted as
  one (about 150 were not, among them everything laplace 0.5 added), and a
  server test keeps the grammar's list equal to laplace's registry.
- Snippets: `target`, `target-batched`, `model`, `kernel-batches`.
- Fixtures: the shipped `sgld` and `sghmc`, a batched and a full-data
  target; two older fixtures gained array capacities, which laplace 0.5
  asks for.

## 0.5.0 (not published)

Needs `laplace-lsp` 0.2.0 for the sampler-file features and for test files.
With an older server, they get highlighting and snippets only.

### Added: library tests (laplace 0.4)

- **`.laplacetest` files** (a library's `tests/*.laplacetest`): a language
  of their own, with the Laplace file icon. Highlighting for `test "<name>"
  { }` headers and the assertions `expect_true`, `expect_eq`, `expect_near`
  and `expect_rel_near`; test bodies highlight as Stan, like a `.laplace`
  file. A reserved `@attribute` before `test` is marked invalid.
- Live diagnostics, completion, hover and go-to-definition for test files
  (from `laplace-lsp` 0.2.0; see its changelog).
- Snippets: `test`, one per assertion, and `library`.
- Math symbols (when turned on) are drawn in test files too.

### Added: `/** ... */` comments (laplace 0.4)

- `/* ... */` block comments highlight as comments in `.laplace`,
  `.laplacelib` and `.laplacetest`. They used to highlight as code.
- A `/** ... */` block is a documentation comment, as in laplace 0.4, with
  `@laplace` and the doc tags highlighted like the `//` form.
- Toggle Block Comment works in these files.

### Added: the sampler extensions, experimental

The sampler extensions in `laplace` 0.3.0 are experimental, and so is this
support.

- Highlighting in `.lapkernel`:
  - `@warmup`, `array[]` (a type only before `[]`), and `functions { }`
    at the top level;
  - `@adapt(trajectory_length)`, and the `@adapt` arguments `stat`,
    `target`, `increases`, `gain`, `from` and `factor`, with `"…"`
    strings and `true`/`false`;
  - the context values `is_warmup` and `iteration`;
  - `log_density_hessian`, `hessian_vector`, `stat`, `append`, `select`
    and `eigendecompose_sym`.
- **Population kernels.** `kernel <name> uses population {` colours
  `uses population`. Inside that kernel only, `others`, `others_lp`,
  `n_others`, `shared_archive` and `n_shared_archive` are context values.
  Everywhere else they are ordinary names, as in laplace.
- Highlighting in `.lapsampler`:
  - `init { optimize(…); metric = …; }`;
  - the top-level `hessian = finite-diff | autodiff;`;
  - `population { size; adapt; init_jitter; shared_archive { initial;
    thin; max; } }`.
- Snippets, each checked by `laplace sampler check` with no warning:
  - `.lapkernel`: `kernel-population` (a DE-MC population kernel),
    `adapt-stat` (`@adapt(step_size, stat = …)`) and `stat`;
  - `.lapsampler`: `population`, `population-archive` and `init`
    (`optimize`).

  These tests need a `laplace` CLI built from the pinned commit or later.
- `.lapkernel`: `"` auto-closes (outside comments) and surrounds a
  selection, for statistic names in `stat("name", x)` and
  `@adapt(…, stat = "name")`.
- Hover, completion and signature help for all of the above, from
  `laplace-lsp` 0.2.0 (its CHANGELOG has the details). Population names
  are completed and hovered only inside a `uses population` kernel;
  `stat = "` offers the kernel's own statistic names; the `init`,
  `population` and `shared_archive` settings complete with their words.
- README: a "Sampler extensions" section.

### Added: sampler files, experimental

Custom samplers are experimental in `laplace` 0.3.0, and so is this support.

- Two new languages: `.lapkernel` (a custom kernel) and `.lapsampler`
  (which kernel updates which parameters).
  - Highlighting. The context values `q`, `lp`, `grad`, `dim` and `metric`
    are scoped `constant.language`, so themes colour them apart from your own
    variables.
    `break` and `continue` are control keywords, like `while`.
  - Comments, brackets and indentation.
  - Snippets. `kernel` and `kernel-direct` are what
    `laplace new kernel` writes.
  - The Laplace file icon in the "Laplace" file icon theme, as for
    `.laplace` and `.laplacelib`.
- Live diagnostics, from the same code as `laplace sampler check`. A sampler
  names kernel files and packages; those are read and checked too. Saving a
  kernel re-checks the open samplers.
- Hover:
  - in `.lapkernel`, the built-ins, including the context values (`q`, `lp`,
    `grad`, `dim`, `metric`: scale, cost, behaviour under a block), laplace's kernel math library
    (`inv_logit`, `log1p_exp`, `log_sum_exp`, ...), `@adapt` and its tags
    (`step_size`, `metric`, `target_accept`), and `propose`/`move` in depth;
  - in `.lapsampler`, kernels (what `laplace sampler doc` prints),
    combinators and settings.
- Completion:
  - in `.lapkernel`, built-ins (in `tuning { }`, only those a default may
    use);
  - in `.lapsampler`: `block`/`rest`; kernels and combinators; a kernel's
    settings with their defaults; and the model's parameters inside
    `block(...)`.
- Go to definition from a kernel in a `.lapsampler`:
  - a package or local kernel opens its `.lapkernel`;
  - a built-in opens its Rust source, read-only.
- Signature help for combinators and kernel calls.

### Changed

- The extension now also activates on the two new languages.
- The `.laplace` and `.laplacelib` support is unchanged.

## 0.4.0 and earlier

See the git history of `vscode-laplace/`.
