# Extensions Phase 2 report (hover, completion, signature help)

Plan: `laplace_language_support_ext.md`, Phase 2. Branch
`editor-ext/phase-2`, stacked on `editor-ext/phase-1` (`e5cfea8`).
Nothing is pushed. laplace is still pinned to `b841a1f`.

## Done

| Step | Where | Commit | What |
| --- | --- | --- | --- |
| 1 | laplace `editor-api/ext-symbols` | `ec1c525` | Editor API: re-export the B1 sampler tables from `editor`; document C2 in `lsp-integration.md` (reported separately below) |
| 2–4 | laplace_tools | `26f31c1` | Hover, completion and signature help for the extensions; 15 new tests |
| — | laplace_tools | next commit | This report |

Hover, completion and signature help share the same helpers (the
population-kernel test, the `@adapt` tag finder, the sampler section
tables), so steps 2–4 are one commit rather than three.

## What Phase 2 adds

All text comes from laplace's editor API and its doc strings. The LSP
writes no new wording about the extensions, apart from short `detail`
lines such as `adapt = shared; (population)`.

### Hover
- **`.lapkernel`:**
  - `@warmup` → `WARMUP_DOC`; `array` before `[]` → `ARRAY_DOC`.
  - `uses` / `population` in the kernel header → `POPULATION_DOC` and
    the list of population signatures.
  - The population values (`others`, `others_lp`, `n_others`,
    `shared_archive`, `n_shared_archive`) → their signature and doc,
    **only inside a `uses population` kernel**. In an ordinary kernel
    they are the user's own names and get no hover.
  - Any `@adapt` argument (`stat`, `target`, `increases`, `gain`,
    `from`, `factor`, `target_accept`) → the doc of the tag it belongs
    to. This generalizes the old `target_accept` → `step_size` mapping.
    The trajectory_length doc includes "MCLMC … approximate", and
    `log_density_hessian`'s says a full Hessian is for small models.
  - New built-ins (`stat`, `append`, `select`, `eigendecompose_sym`,
    `log_density_hessian`, `hessian_vector`, `is_warmup`, `iteration`)
    came for free through `builtins()`.
- **Kernel hover now finds names inside expressions** (`q[1]`, `a*dim`,
  `others_lp[r1]`). Before, the sampler's tokenizer was used, so an
  index or an operator right after a name hid it. This is a fix for
  pre-existing behaviour, pinned by its own test.
- **`.lapsampler`:**
  - `population {` → `POPULATION_DOC`; `shared_archive {` →
    `SHARED_ARCHIVE_DOC`.
  - Their settings → `name = default;`, doc, words and default.
  - `init {`, `optimize(`, its arguments and `metric =` → the optimize
    item's signature and doc.
  - Top-level `hessian =` → `hessian = finite-diff | autodiff;` and doc.
  - Context-sensitive: `adapt =` in `population { }` is the setting,
    `adapt(` on a kernel line is still the combinator, and `thin` in
    `draws { }` is not the archive's `thin`.

### Completion
- **Population values** only in a `uses population` kernel's
  `functions`, `init` and `step`. Never in tuning defaults, never in the
  file's top-level `functions { }` (A5), never in an ordinary kernel.
- **`@adapt(…, stat = "|`** offers the names the kernel reports with
  `stat("…", …)`, in order of first use. With the closing quote already
  auto-closed (Q14), only the name is inserted; without a quote, the
  quoted name. Nothing is offered inside any other string.
  - `"` is a new completion trigger character. `.laplace` files ignore
    it, as they ignore the other non-`:` triggers (stdio test).
- **`population { }`**: the settings not yet written, plus the
  `shared_archive { }` sub-block if there is none; after `adapt =` its
  words.
- **`shared_archive { }`**: the settings not yet written.
- **`init { }`**: `optimize(…);` if absent and `metric`; after
  `metric =` its words. Inside `optimize(`: the arguments not yet given;
  after `method =` / `on_failure =` their words.
- **Top level**: the words after `hessian =`. A new statement at the
  top level still offers nothing (the existing test is unchanged).

### Signature help
- **`.lapkernel` (new):** every built-in function call, and the
  population functions in a population kernel. All overloads are sent;
  the active one is the first with more parameters than the argument
  index. `select` has 5, `size` 3.
  - Parameters are read from the parentheses after the name, not the
    first `(`: `log_density_hessian`'s label starts with
    `tuple(real, vector[dim], matrix[dim, dim])`.
  - Values (`is_warmup`, `iteration`, `dim`, …) have none.
- **`optimize(…)` in `init { }`:** the signature from `init_items()`,
  with the active parameter chosen by the name being typed or the first
  not yet given. Parameters with words document them
  (`One of: \`error\`, \`restart\`.`).
- The backend now answers `textDocument/signatureHelp` for
  `.lapkernel` and sends a list of signatures.

## Changed existing files
- `laplace-lsp/src/sampler/features.rs`: everything above. The old
  `in_adapt_tag` became `adapt_tag_open` / `adapt_tag_at`;
  `label_parameters` gained `label_parameters_from`; kernel completion
  items share `builtin_item`.
- `laplace-lsp/src/backend.rs`: signature help for `.lapkernel`,
  `signature_help_of` for several signatures, the `"` trigger.
- `laplace-lsp/src/sampler/features/tests.rs`, `tests/stdio.rs`: new
  tests only. **No existing test changed.**
- `laplace-lsp/CHANGELOG.md`.
- vscode-laplace: nothing. The extension already forwards hover,
  completion and signature help to the server for all three languages.

## laplace changes (separate, not pushed)

Branch `editor-api/ext-symbols` from `main` `b841a1f`, commit
`ec1c525`:
- `editor` now re-exports `init_items`, `init_settings`,
  `sampler_settings`, `sampler_sections`, `InitItem` and
  `SamplerSetting`. `lsp-integration.md` already called them editor API,
  but they were only public in `symbols`. No behaviour change.
- `lsp-integration.md` documents the C2 population API
  (`population_builtins` and where it applies, `population_settings`,
  `shared_archive_settings`, the two docs, the warnings).
- One test that every documented table is reachable from `editor`.
- Checks: fmt, clippy, the whole workspace (1127 passed, 0 failed).

Until laplace_tools pins a commit with this change, the LSP imports
those four tables from `laplace_sampler_syntax::symbols::`. I also ran
the LSP tests against the branch (cargo `--config patch`, lock
restored): 154 + 10 passed. Moving the pin is a one-line change for
Phase 3, after the branch is merged.

## Checks

Each commit checked out on its own in a worktree: `cargo fmt --check`,
`cargo clippy --all-targets --locked -D warnings`, `cargo test --locked`,
`LAPLACE_REQUIRE_CLI=1 npm test`.

| Commit | fmt | clippy | LSP tests | npm unit | grammar |
| --- | --- | --- | --- | --- | --- |
| `e5cfea8` (Phase 1 end) | ok | ok | 149 / 0 | 68 | 59 |
| `26f31c1` | ok | ok | 164 / 0 | 68 | 59 |

## Decisions made during the phase
- **Kernel hover uses an identifier tokenizer.** Needed for
  `others_lp[r1]` and `array[]`; it also fixes hover on any indexed or
  operated-on name. Sampler hover keeps its tokenizer.
- **Population names follow the checker exactly:** legal in a
  population kernel's `functions`, `init`, `step`; not in tuning.
- **`stat` names come from the same file only**, as the plan says
  ("the stat("…") calls in the same kernel"). No cross-file lookup.
- **No top-level section completion.** The plan asks for settings
  *inside* the three blocks; offering `population`/`init` at a new
  top-level statement would change an existing tested behaviour. Can
  be added later if wanted.

## Open questions
None new.

## Risks
- The sampler-side matching of settings uses the enclosing block and
  the statement text, not a parser. Odd layouts (two statements on one
  line before the cursor) are handled by statement splitting on `;`;
  a setting whose value is split across lines still completes words.
- Signature help picks the overload by argument count only, as there is
  no type information. For `select` all five overloads have three
  parameters, so the first is shown; the user can page through them.

## Manual checklist for Metodi

Install the build below, then open `fixtures/sampler/coverage-ext/`
and `fixtures/sampler/laplace-sample-ext/population/`:

1. In `population_ext.lapkernel`, hover `others_lp`, `n_others`,
   `shared_archive`: signature + "Population kernels only".
2. Same names in `ordinary_names.lapkernel`: no hover, and typing
   `oth` offers nothing population-related.
3. Hover `uses population` in the header: the population doc and the
   five signatures.
4. Hover `@warmup`, `array` in `array[] real`, and `gain` / `stat`
   inside `@adapt(step_size, …)`.
5. In an `@adapt(step_size, stat = "")`, put the cursor between the
   quotes and trigger completion (or retype `"`): the kernel's stat
   names.
6. Type `select(` and `log_density_hessian(` in a step: signature help,
   overloads pageable for `select`, the parameter after the tuple return
   type for the Hessian.
7. In `ext_population.lapsampler`, inside `population { }` trigger
   completion on an empty line: only settings not yet written (and
   `shared_archive` if missing); `adapt = ` offers `shared`,
   `per_member`.
8. In `ext_init.lapsampler`: completion inside `init { }` and inside
   `optimize(`; signature help on `optimize(`; `metric = ` words.
9. Hover `population {`, `shared_archive {`, `size`, `hessian`.
10. Regression: a `.laplace` file still completes `pkg::` and typing `"`
    in a `.laplace` string pops nothing up.

### Builds for testing (not installed)
- VSIX:
  `/home/metodi/Data_Science_Projects/laplace/target/editor-ext/laplace-lang-0.5.0-ext-phase2.vsix`
- LSP:
  `/home/metodi/Data_Science_Projects/laplace/target/editor-ext/lsp/release/laplace-lsp`

Your `~/.local/bin/laplace-lsp` symlink still points at the default
release build, which I did not touch.
