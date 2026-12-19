# Extensions Phase 1 report (highlighting, snippets, severity)

Plan: `laplace_language_support_ext.md`, Phase 1. Branch
`editor-ext/phase-1`, stacked on `editor-ext/phase-0`, which is stacked
on `laplace/pin-c767226` (Q10). Nothing is pushed.

## Done

| Step | Commit | What |
| --- | --- | --- |
| 1 | `d9edfff` | Pin laplace to `main` `b841a1f` (the sampler extensions); update the 4 tests whose expected text the extensions reworded (Phase 0 §0.3); Q10–Q13 answered |
| 2 (plan 1.1) | `6e199d8` | TextMate grammars for every token in the Phase 0 table; extension fixtures and snapshots; assertion tests for the population context |
| 3 (plan 1.2) | `b8f44f7` | Six snippets, each checked by `laplace sampler check` with no warning |
| 4 (plan 1.3) | `5f19892` | Severity: tests that warnings reach the editor as warnings |
| 5 (plan 1.4) | `3a78b98` | The `hybrid_simplex` fixture fix (laplace Q38), and a test that every working fixture checks |
| — | next commit | This report and Q14 |

I moved the pin first (step 1): the grammar fixtures, snippet checks and
severity tests all need a checker that knows the extensions.

## What Phase 1 adds

### Highlighting (`.lapkernel`)
- **New tokens:**
  - `@warmup` (an annotation);
  - `array[]` (a type, only before `[]`);
  - `"…"` strings;
  - inside `@adapt(…)`: the tag `trajectory_length` and the values `true`
    and `false`;
  - the context values `is_warmup` and `iteration`;
  - the context functions `log_density_hessian` and `hessian_vector`;
  - the built-ins `stat`, `append`, `select` and `eigendecompose_sym`.
- **Already covered:** top-level `functions { }` was matched by the
  existing block rule, and `@adapt` argument names by the generic
  `name =` rule. That includes `gain`, `stat`, `target`, `increases`,
  `from` and `factor`.
- **Population kernels:**
  - `kernel <name> uses population {` opens a scope,
    `meta.kernel.population.lapkernel`. Inner braces are balanced, so the
    scope closes at the kernel's own `}`.
  - Inside it, `others`, `others_lp`, `n_others`, `shared_archive` and
    `n_shared_archive` are `constant.language.context.population.lapkernel`.
  - Outside it they are plain identifiers, and so are `uses`,
    `population` and `array`, as in the pest grammar.
- **Limit:** a header split over lines (`kernel k uses population` then
  `{` on the next line) still colours `uses population`, but gets no
  context scope. TextMate needs the `{` on the header's line to open the
  scope. Every population kernel in laplace has it there. The fixture
  `coverage-ext/split_header.lapkernel` documents the behaviour.

### Highlighting (`.lapsampler`)
- `init { }`, `population { }` and `shared_archive { }` (nested) are now
  scoped blocks (`meta.block.*`):
  - `optimize` is a keyword, and its arguments are parameters;
  - `name = word;` values (`hessian_adapt`, `per_member`, `lbfgs`,
    `restart`, …) are `constant.language.setting-value.lapsampler`.
- The top-level `hessian = finite-diff | autodiff;` is scoped the same
  way; the hyphen is part of the word.
- Because the blocks are scoped, `adapt` and `thin` inside them are
  settings, while `adapt(` in a kernel line is still the combinator.

### Snippets

| Language | Prefix | Inserts |
| --- | --- | --- |
| `.lapkernel` | `kernel-population` | a DE-MC `uses population` kernel (the shape of laplace's C2/C3 fixture) |
| `.lapkernel` | `adapt-stat` | `@adapt(step_size, stat = "…", target = …, increases = false\|true)` |
| `.lapkernel` | `stat` | `stat("…", value);` |
| `.lapsampler` | `population` | `size`, `adapt` (`shared`\|`per_member`), `init_jitter` |
| `.lapsampler` | `population-archive` | `size` and `shared_archive { initial; thin; max; }` |
| `.lapsampler` | `init` | `optimize(starts = …, on_failure = restart\|error)` |

Defaults come from laplace's symbol API (`adapt = shared`,
`init_jitter = 0.1`, `thin = 10`, `on_failure = restart`). All six are
labelled *Experimental*.

**Two deviations from the plan:**
- **The plan's one "population block with the archive settings" is two
  snippets.** An archive only makes sense when a kernel reads
  `shared_archive`, and with the DE-MC kernel snippet it is a warning
  ("no kernel reads `shared_archive`"). So `population` has no archive,
  and `population-archive` is for DE-MC-Z-style kernels.
- **The plan's one "`@adapt(step_size, stat = …)` tag with a `stat(…)`
  call" is two snippets,** because the two go in different blocks
  (`tuning` and `step`).

### Severity
- The LSP already mapped `Severity::Warning` to
  `DiagnosticSeverity::WARNING` (`sampler.rs`). Nothing in the LSP or the
  extension treats "has diagnostics" as failure: the extension's only
  status-bar messages confirm two toggles.
- New tests pin it:
  - an unguarded `@warmup` write is one WARNING on the written name
    (line 8, columns 4–8);
  - the guarded form has no diagnostics;
  - a sampler using a kernel that only warns gets no error;
  - both archive mismatches are single WARNINGs, and the matched forms
    are clean.

### Fixtures
- **`fixtures/sampler/laplace-sample-ext/`:** the 34 kernels and samplers
  the extensions added to `laplace-sample/tests/fixtures/`, copied at
  `b841a1f` with their subfolders.
  - One copied path didn't resolve here, the same bug class as Q38:
    `population/rwm_ordinary.lapsampler`. It now names the existing
    `laplace-sample/rwm.lapkernel` copy.
- **`fixtures/sampler/coverage-ext/`**, written for the tokens the copies
  don't use:
  - `others_lp`, `on_failure`, the top-level `hessian =` and
    `init_jitter`;
  - a shared-functions-only file;
  - the population names as plain locals in an ordinary kernel;
  - the split header.
  - Two samplers: `init { }` and `population { }` cannot be combined yet
    (laplace Q27).
- **`grammar-tests/*.test.lapkernel`** (`npm run test:grammar:assert`, now
  part of `npm test`) asserts with `vscode-tmgrammar-test`:
  - that the population names *are* context inside a `uses population`
    kernel;
  - that they *are not* in an ordinary kernel or after the kernel's `}`.

  The plan's "test that `others` is not highlighted as context in an
  ordinary kernel" is now a real assertion, not only a snapshot. I
  checked that a flipped assertion fails. The folder is in
  `.vscodeignore`.
- **`every_working_fixture_has_no_diagnostics`** (LSP) runs every kernel
  and sampler under `laplace-sample/`, `laplace-sample-ext/` and
  `coverage-ext/` (47 files) through the LSP's diagnostics. It fails on
  the unfixed `hybrid_simplex` (checked) and passes now.
- **The `hybrid_simplex` fix:** the copy names its sibling
  `./mala.lapkernel`. The README records both path changes.

### Your nexus kernels (Q11 = b)
Not copied. I copied your 7 tracked kernels (MCLMC left out) to the
scratchpad and snapshotted them with the old and the new grammar. **The
snapshots are identical:** no regression, and none of them uses an
extension token yet. They get copied as fixtures once you commit them.

## Changed existing files

| File | Change |
| --- | --- |
| `laplace-lsp/Cargo.toml`, `Cargo.lock` | pin `b841a1f`, comment |
| `laplace-lsp/CHANGELOG.md` | the pin, and that warnings are warnings |
| `laplace-lsp/src/sampler/tests.rs` | 2 updated expectations; severity tests; the fixture test |
| `laplace-lsp/src/sampler/features/tests.rs` | 2 updated hover expectations |
| `vscode-laplace/syntaxes/lapkernel.tmLanguage.json`, `lapsampler.tmLanguage.json` | the new rules (additions; four existing rules extended) |
| `vscode-laplace/snippets/lapkernel.json`, `lapsampler.json` | six snippets (additions only) |
| `vscode-laplace/src/test/samplerSnippets.test.ts` | five tests (additions only) |
| `vscode-laplace/package.json` | `test:grammar:assert`, in `npm test` |
| `vscode-laplace/.vscodeignore` | `grammar-tests/**` |
| `vscode-laplace/CHANGELOG.md` | the extension highlighting and snippets, experimental |
| `vscode-laplace/fixtures/sampler/README.md` | the new folders and the two path changes |
| `vscode-laplace/fixtures/sampler/laplace-sample/hybrid_simplex.lapsampler` (+ `.snap`) | the Q38 fix |
| `docs/editor/open-questions.md` | Q10–Q13 answered; Q14 |

The four extended grammar rules:
- `kernel-header` (optional `uses population`);
- the `@adapt` kind list;
- `context-functions`;
- `context-values` and `builtin-functions` (new names added to the
  lists).

## Checks

Each commit was checked out on its own in a separate worktree, with the
CLI built from laplace `b841a1f` first on PATH and `LAPLACE_REQUIRE_CLI=1`.
Each ran `cargo fmt --check`, clippy `-D warnings --locked`, the LSP
tests and the full `npm test` (lint, unit tests, grammar snapshots and
assertions, bundle check):

| Commit | fmt | clippy | LSP tests | `npm test` |
| --- | --- | --- | --- | --- |
| `d9edfff` | ok | ok | 144 passed | ok: 63 unit, 17 grammar |
| `6e199d8` | ok | ok | 144 passed | ok: 63 unit, 59 grammar |
| `b8f44f7` | ok | ok | 144 passed | ok: 68 unit, 59 grammar |
| `5f19892` | ok | ok | 148 passed | ok: 68 unit, 59 grammar |
| `3a78b98` | ok | ok | 149 passed | ok: 68 unit, 59 grammar |

(LSP tests = the unit tests plus the 9 `tests/stdio.rs` tests. "Grammar" =
the snapshot files plus the assertion files.)

**Also checked:**
- Every new fixture checks with `laplace sampler check`, now enforced
  by the LSP test.
- Each snippet test was run against your installed CLI too. See the
  first risk.

## Decisions made during the phase

- **The pin moved first** (step 1, not part of the plan's numbering): the
  later steps need a checker that knows the extensions.
- **Two snippets each** for the archive and for stat adaptation (above).
- **Snippets must check with no warning,** not only without errors. A
  snippet shouldn't start you off with a squiggle.
- **Grammar assertions live in `grammar-tests/`,** outside `fixtures/`, so
  the snapshot glob doesn't pick them up.
- **I did not install anything.** Earlier phases installed the VSIX into
  Positron themselves. This time the VSIX and server are built under
  `laplace/target/editor-ext/`, and the checklist starts with the install
  commands. Your `laplace-lang-0.5.0.vsix` and `~/.local/bin/laplace-lsp`
  are untouched.

## Open questions

- **Q14:** `.lapkernel` has strings now (A3). Should `"` auto-close? Today
  it doesn't, and a test says "the language has no strings".
  Recommendation: auto-close `"` outside comments, and update that test.
  Small, and not done without your say.

## Risks

- **Your installed CLI is older than the pin.** `laplace 0.3.0
  (b279617)` predates the extensions. With it first on PATH, the five new
  snippet tests fail: correctly, because that CLI does not know the
  syntax. CI installs the pinned commit, so it is unaffected. Locally,
  `npm test` passes once your `laplace` and `laplace-sample` are rebuilt
  from laplace `main`. I didn't install over them.
- **The split-header limit** (above): cosmetic, and documented by a
  fixture.
- **The fixed built-in list** in the kernel grammar does not include
  laplace #12's 119 standard-library functions. They are coloured by the
  generic function-call rule (`entity.name.function`), as before this
  phase. Unchanged and not a regression, but worth knowing if a theme
  makes the difference visible.

## Highlighting tokens for laplace_tools

Not applicable: this is laplace_tools. The tokens are implemented above.

## Manual checklist for Metodi

**Setup.** Install the builds from this branch:
```sh
positron --install-extension ~/Data_Science_Projects/laplace/target/editor-ext/laplace-lang-0.5.0-ext-phase1.vsix --force
```
Then point the extension at the new server. Either set
`"laplace.serverPath": "/home/metodi/Data_Science_Projects/laplace/target/editor-ext/lsp/release/laplace-lsp"`,
or copy that binary over `~/.local/bin/laplace-lsp` yourself. Then run
**Developer: Reload Window**.

1. **The C3 DE-MC-Z kernel:** open
   `~/Data_Science_Projects/laplace/laplace-sample/tests/fixtures/population/demcz.lapkernel`.
   - [ ] `uses population` in the header has its own colour.
   - [ ] `n_shared_archive` and `shared_archive` in `step` are coloured
     like `dim` and `q` (context), not like your own variables.
   - [ ] No squiggles.
2. **Population names in an ordinary kernel:** in a scratch `.lapkernel`,
   type `kernel-population` and accept the snippet.
   - [ ] The result is a DE-MC kernel, with no squiggles.
   - [ ] Remove ` uses population` from the header: `others` and
     `n_others` lose their context colour, and become errors ("unknown
     name").
   - [ ] Put it back.
3. **A population sampler:** in a new `.lapsampler` next to that kernel,
   type `sampler`, then replace `rest : nuts()` with
   `rest : adapt(./<your kernel>.lapkernel)`. Above `warmup`, type
   `population`.
   - [ ] `size`, `adapt`, `init_jitter` are coloured as settings; `shared`
     as a value; and there are no squiggles.
   - [ ] Now try `population-archive` instead: there is a **yellow
     warning** squiggle on `shared_archive` (no kernel reads it). The
     Problems panel counts it as a warning, not an error.
4. **An optimize-init sampler:** open
   `~/Data_Science_Projects/laplace/laplace-sample/tests/fixtures/optimize/hessian_metric_adapt.lapsampler`.
   - [ ] `init`, `optimize`, its argument names, and `hessian_adapt` are
     coloured.
   - [ ] In a scratch sampler, the `init` snippet inserts
     `optimize(starts = 4, on_failure = restart);`, with `restart`/`error`
     offered as a choice.
5. **An SMMALA kernel:** open
   `~/Data_Science_Projects/laplace/laplace-sample/tests/fixtures/smmala_softabs.lapkernel`.
   - [ ] `log_density_hessian` and `eigendecompose_sym` are coloured as
     functions, and the dense `matrix[dim, dim] … @adapt(metric)` line
     reads normally.
   - [ ] No squiggles.
6. **The warning squiggle (A4):** in any kernel, add
   `state { real seen = 0 @warmup; }` and, in `step`, `seen += 1;`.
   - [ ] `@warmup` is coloured.
   - [ ] `seen` in the write has a **yellow warning** ("written outside
     `if (is_warmup)`"), not a red error.
   - [ ] Wrap the write in `if (is_warmup) { … }`, and the warning goes
     away.
7. **Nothing regressed:**
   - [ ] a `.laplace` model and the `laplace-langevin` kernels look as
     before;
   - [ ] the earlier hover and completion still work.

**STOP 1.** Waiting for your approval (and an answer on Q14) before
Phase 2.
