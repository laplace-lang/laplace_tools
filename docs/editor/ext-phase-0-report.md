# Extensions Phase 0 report (survey, no feature work)

Plan: `laplace_language_support_ext.md`, Phase 0. Branch
`editor-ext/phase-0`, started from `laplace/pin-c767226` (the newest pin;
see Q10). This phase changes no code: it adds this report and four open
questions.

**Inputs:**
- the `laplace` repo at `main` = `b841a1f`, which contains the sampler
  extensions (merged as `08a5b77`) and the 0.3 guide;
- the extension reports `docs/sampler/ext-phase-{0,a1..a5,b1,c1..c4}-report.md`;
- the pest grammars and the semantic checker in `laplace-sampler-syntax`.

## 0.1 Status of the base plan (`laplace_language_support.md`)

**All five phases (0–4) are done and merged.** PR #7 (`editor/phase-4`)
was merged into `main` on 2026-11-26. The leftovers the plan asks about:

| Item | State |
| --- | --- |
| LSP startup fix (the `-32700` at start) | Fixed in base Phase 0/2 (Q1); `tests/stdio.rs` covers it. Passes. |
| Dependency on the syntax crate | Done (Q2): `laplace-sampler-syntax` by git, no libclang. |
| Diagnostics, hover, completion, go-to-definition, signature help | Done (base Phases 2–3), tested. |
| Release prep, CI | Done (base Phase 4). |

**Not merged, still open:**
- **PR #8** (`laplace/pin-05d02d8`): it pins laplace to `05d02d8` (the
  kernel standard library). It is open and not merged.
- **`laplace/pin-c767226`**: one commit on top of PR #8 (`break` and
  `continue` in `.lapkernel`, pin `c767226`). It is local only and has no
  PR.

So `main` still pins laplace `3051d20`. This branch stacks on both pin
commits (Q10).

**Baseline on this branch, at pin `c767226`:**

| Check | Result |
| --- | --- |
| LSP tests | 135 + 9 passed |
| `cargo fmt --check` | ok |
| clippy `-D warnings` | ok |
| Extension lint | ok |
| Extension unit tests | 63 passed |
| Grammar snapshots | 17 passed |
| Bundle check | ok |

## 0.2 Token inventory

All tokens from the reports' "Highlighting tokens" sections are merged
below and checked against the grammars (`lapkernel/grammar.pest`,
`lapsampler/grammar.pest`) and the checker that validates names after
parsing (`lapkernel/check.rs`, `lapsampler/mod.rs`, `symbols.rs`).
**Every token below exists in the code.**

**Two tokens are missing from the reports** (marked ★). Both were added
at a phase *review*, after the phase report's token section was written.
The code wins:
- `gain` (A3 review, Q31, `9baf199`);
- `hessian_adapt` (B1 review 2, `121d328`).

### `.lapkernel`

| Token | Kind | Context | Phase | Grammar / checker |
| --- | --- | --- | --- | --- |
| `eigendecompose_sym` | built-in function | expressions | A1 | stdlib registry ✓ |
| `select` | built-in function | expressions | (stdlib, laplace #12) | stdlib registry ✓; already in the old pin, so not new here |
| `matrix[dim, dim] … @adapt(metric)` | no new token: a dense metric | `tuning { }` | A1 | `adapt_tag` ✓ |
| `log_density_hessian`, `hessian_vector` | built-in context functions | expressions | A2 | `HESSIAN_FUNCTIONS` ✓ |
| `stat` | built-in function | `step { }` | A3 | builtins ✓ |
| `"…"` | string literal (one line, no escapes) | first argument of `stat()`; value of `stat =` | A3 | `string_lit` ✓ |
| `stat`, `target`, `increases` | `@adapt` argument names | `@adapt(step_size, …)` | A3 | `ARGS` in `check.rs` ✓ |
| ★ `gain` | `@adapt` argument name (a positive number) | `@adapt(step_size, …)` | A3 review | `ARGS` ✓ |
| `true`, `false` | argument values | `increases =` | A3 | checker ✓ (not keywords) |
| `array` + `[]` | **contextual** type keyword, only when `[]` follows | declarations, parameter and return types | A4 | `array_type`, `fun_array_type` ✓; not in `keyword` |
| `@warmup` | annotation | after a `state { }` field's declaration | A4 | `warmup_tag` ✓ |
| `is_warmup`, `iteration` | context values | `step`, `init`, `functions` | A4 | builtins ✓ |
| `append` | built-in function | expressions | A4 | builtins ✓ |
| `functions` | block keyword, now also at the **top level** | outside the kernel, or alone in a file | A5 | `file`, `shared_functions` ✓ |
| `trajectory_length` | `@adapt` tag kind | `tuning { }` | B1 | `adapt_tag` ✓ |
| `from`, `factor` | `@adapt` argument names | `@adapt(trajectory_length, …)` | B1 | `check.rs` ✓; `from` only accepts `"ess"` |
| `uses`, `population` | contextual keywords, **header only**: `kernel <name> uses population {` | kernel header | C2 | `uses_population` ✓; not in `keyword` |
| `others`, `others_lp`, `n_others`, `shared_archive`, `n_shared_archive` | read-only context values | **only inside a `uses population` kernel**; ordinary identifiers elsewhere | C2 | `population_builtins()` ✓, separate from `builtins()` |

### `.lapsampler`

| Token | Kind | Context | Phase | Grammar / checker |
| --- | --- | --- | --- | --- |
| `init` | section keyword | top level of `sampler { }` | B1 | `kw_init` ✓ |
| `optimize` | statement keyword (call-like) | inside `init { }` | B1 | `kw_optimize` ✓ |
| `method`, `starts`, `iterations`, `on_failure` | argument names | inside `optimize(…)` | B1 | `init_items()` ✓ |
| `lbfgs`; `error`, `restart` | value words | `method =`; `on_failure =` | B1 | ✓ |
| `metric` | setting name | `init { metric = …; }` | B1 | `init_settings()` ✓ |
| `hessian` | value word | `init { metric = hessian; }` | B1 | ✓ |
| ★ `hessian_adapt` | value word | `init { metric = hessian_adapt; }` | B1 review 2 | `init_settings()` ✓ |
| `hessian` | setting keyword | **top level**: `hessian = …;` | B1 | `kw_hessian` ✓ |
| `autodiff`, `finite-diff` | value words (`finite-diff` has a hyphen) | after top-level `hessian =` | B1 | `hessian_mode` ✓ (accepts `-`) |
| `population` | section keyword | top level | C2 | `kw_population` ✓ |
| `size`, `adapt`, `init_jitter` | setting names | inside `population { }` | C2 | `population_settings()` ✓ |
| `shared`, `per_member` | value words | `adapt =` inside `population { }` | C2 | ✓ |
| `shared_archive` | nested block keyword | inside `population { }` | C2 | `kw_shared_archive` ✓ |
| `initial`, `thin`, `max` | setting names | inside `shared_archive { }` | C2 | `shared_archive_settings()` ✓ |

### Ambiguities a highlighter must handle

**Resolved by file type:**
- `shared_archive` is a context value in `.lapkernel` and a sub-block in
  `.lapsampler`.

**Resolved by the enclosing section:**
- `adapt` is the combinator in `kernel { }` and a setting in
  `population { }`.
- `thin` is a `draws { }` setting and a `shared_archive { }` setting.
- `hessian` is the top-level setting, and a value word in `init { }`.
- `metric` is an `@adapt` tag kind in `.lapkernel`, and an `init { }`
  setting in `.lapsampler`.

**Not reserved:** `uses`, `population` and `array` are identifiers
everywhere except their one position: `real uses = 1;` checks. So are
the five population names outside a `uses population` kernel. A TextMate
grammar can follow that with begin/end scopes:
- `array` only when `\s*\[\s*\]` follows;
- `uses population` only after `kernel <name>`;
- the population names only inside a kernel whose header matched `uses
  population`.

That last rule is the one real TextMate limit. The kernel's body must
become a scope that starts at a header containing `uses population`.
That works because the header and the `{` are on one line in every file
I have found. A header split over lines would lose the context colour,
but nothing worse (Phase 1 will test it).

**Not a sampler token:** `population = N` in `tests/<kernel>.test.toml`
(C3). laplace_tools does nothing with test files (Q12).

## 0.3 Editor API changes since the base plan

These are compared between the current pin `c767226` and `main`. The
public API **only gained items**: no signature or existing field changed.

**`editor.rs`:**
- `shared_functions(path, source) -> Vec<SharedFunction>` (A5), with
  `name`, `signature`, `file`, `line`, `column` and `doc`, for completion
  and go-to-definition inside a package.

**`symbols.rs`:**

| Item | Phase | Use |
| --- | --- | --- |
| `WARMUP_DOC`, `ARRAY_DOC` | A4 | hover for `@warmup` and `array[]` |
| `InitItem` / `init_items()` | B1 | `optimize` with signature, doc, settings (words per argument) and an example that checks |
| `init_settings()` | B1 | `metric` → `hessian`, `hessian_adapt` |
| `sampler_settings()` / `SamplerSetting` | B1 | top-level `hessian` → `finite-diff`, `autodiff`, with doc |
| `sampler_sections()` | B1, C2 | `library`, `kernel`, `warmup`, `draws`, `init`, `population` |
| `population_builtins()` | C2 | the five population context values, separate from `builtins()` |
| `POPULATION_DOC`, `SHARED_ARCHIVE_DOC` | C2 | hover for the section and the sub-block |
| `PopulationSetting` / `population_settings()`, `shared_archive_settings()` | C2 | name, words, default, doc |

The existing `builtins()`, `ADAPT_DOC` and `adapt_tags()` gained entries
and text: A1 dense metric, A2 Hessian functions, A3 `stat`, A4 warmup,
B1 `trajectory_length`.

**Severity values in use:** `Severity::Error` and `Severity::Warning`.
Both warning sources are new since the pin:

| Source | Warning |
| --- | --- |
| `check_lapkernel` (A4, Q33) | a `@warmup` field written in `step { }` outside an `if`/`while` on `is_warmup` |
| `check_lapsampler` (C2) | a kernel reads `shared_archive`, but `population { }` has no archive |
| `check_lapsampler` (C2) | an archive no kernel reads |

**E11 (population size below 2 × dim) is *not* an editor diagnostic.** It
needs the model's dimension, so it is a run-time warning on
`laplace-sample`'s stderr (`population.rs`). The plan lists it as a
possible checker warning; the code says otherwise.

**The LSP already maps severity correctly:** `sampler.rs:113–114` maps
`Warning` → `DiagnosticSeverity::WARNING`. The extension has no status
bar item or problem count of its own; VS Code's Problems panel counts by
severity. Phase 1.3 is therefore mostly a test: an unguarded `@warmup`
write must show a warning squiggle. Today it can't be tested, because
the pin predates A4.

**`lsp-integration.md` changed** (+36 lines). It documents:
- the severity rule;
- the A4 names and `WARMUP_DOC`/`ARRAY_DOC`;
- `shared_functions`;
- `sampler_sections`, `init_items`, `init_settings`, `sampler_settings`.

It does **not** document the C2 additions (`population_builtins()`,
`population_settings()`, `shared_archive_settings()`, `POPULATION_DOC`,
`SHARED_ARCHIVE_DOC`); only the C2 report does. That is a small doc fix
for the `laplace` repo, which can go on the Phase 2 `editor-api/` branch.

### Building against laplace `main` (checked, nothing committed)

I built `laplace-lsp` with the git dependency patched to the local
`laplace` checkout at `main` (`--config patch…`; `Cargo.lock` restored
afterwards).

**It compiles. 131 of 135 tests pass.** The 4 failures are all expected
wording drift: the tests pin exact text that the extensions rewrote.

| Test | Cause |
| --- | --- |
| `adapt_tags` | the message now ends "expected step_size, metric or trajectory_length" (B1) |
| `step_size_adaptation_needs_a_target` | the message now reads "needs the kernel's objective: a default acceptance target…" (A3) |
| `kernel_hover_explains_propose_and_move_in_depth` | the `move()` doc was rewritten (A3: `stat("accept", a)`); "keeps shrinking" is gone |
| `kernel_hover_on_adapt_explains_adaptation_and_both_tags` | `ADAPT_DOC` now covers dense metrics and `trajectory_length` (A1, B1) |

These are updated in the commit that moves the pin (Phase 1, step 1).

## 0.4 The known fixture bug (Q38 in laplace)

**Confirmed.**
`vscode-laplace/fixtures/sampler/laplace-sample/hybrid_simplex.lapsampler`
is a copy of `laplace-sample/tests/targets/hybrid_simplex.lapsampler`.
It keeps the original's path, `./../../kernels/mala.lapkernel`, which
resolves only inside the laplace repo:

```
hybrid_simplex.lapsampler:4:37: cannot read ./../../kernels/mala.lapkernel: No such file or directory (os error 2)
```

The grammar snapshot test still passes, because highlighting does not
resolve paths. That is why nothing caught it.

**Proposed fix (Phase 1, step 4):**
- point the copy at its sibling, `./mala.lapkernel`, the copy of the same
  kernel in the same folder;
- update its `.snap`;
- note the one-line deviation in `fixtures/sampler/README.md`.

I checked the fixed file in a scratch directory with `laplace-sample
sampler check`, and it checks.

The other half of Q38 (`coverage.lapsampler` naming a package that does
not resolve) is deliberate, and the README says so. No change.

## Open questions (in `open-questions.md`)

- **Q10:** the base branch and the pin: stack on the unmerged pin
  branches, and move the pin to laplace `b841a1f` as Phase 1's first step.
- **Q11:** your nexus kernels as grammar fixtures. 6 of 8 have
  uncommitted A1 fixes, and `MCLMC.lapkernel` is untracked.
- **Q12:** `population = N` in `.test.toml`. laplace_tools has no
  test-file support. Recommend: out of scope.
- **Q13:** a "run sampler test" action (C3/C4 notes). The extension has
  none, so nothing to hide or change. Recommend: out of scope.

## Changed existing files

`docs/editor/open-questions.md`: Q10–Q13 added under "Open". No code,
grammar, snippet or fixture changes. The five untracked files in the
repo root (including this plan) are left as they were: untracked and not
committed.

## Checks

This phase changes docs only. The baseline table in §0.1 is the state of
the branch.

## Highlighting tokens for laplace_tools

Not applicable: this is laplace_tools. The tables in §0.2 are the token
list for Phase 1.

**STOP 0.** Waiting for your approval and answers to Q10–Q13 before
Phase 1.
