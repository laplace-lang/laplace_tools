# Merge plan: editor support for the sampler extensions

Plan: `laplace_language_support_ext.md`, Phase 3. Two repos, with an
order. Every step here is Metodi's to take. Nothing in laplace_tools is
pushed, merged, tagged or published.

## Where things stand

**`laplace`**

| What | Commit | State |
| --- | --- | --- |
| Sampler extensions C1–C4 (`sampler-ext/phase-c4`) | `08a5b77` | merged into `main`, pushed |
| Pre-release guide 0.3 (`docs/guide-0.3-prerelease`) | `b841a1f` | merged into `main`, pushed. **The LSP pins this.** |
| Editor API: B1 tables exported from `editor`, C2 documented (`editor-api/ext-symbols`, `ec1c525`) | `fac7d14` | merged into `main` **locally, not pushed** |
| `v0.3.0` | — | not tagged; CHANGELOG still "Unreleased" |

`fac7d14` changes no behaviour: re-exports, one test, docs.

**`laplace_tools`** (none of these branches is pushed)

| Branch | Base | Tip | What |
| --- | --- | --- | --- |
| `laplace/pin-05d02d8` | `main` | `2e09de9` | PR #8 (open): pin laplace `05d02d8` |
| `laplace/pin-c767226` | `laplace/pin-05d02d8` | `9017f0a` | pin `c767226`; `break`/`continue` in `.lapkernel` |
| `editor-ext/phase-0` | `laplace/pin-c767226` | `2d0721f` | token table, Q10–Q13 |
| `editor-ext/phase-1` | `editor-ext/phase-0` | `e5cfea8` | pin `b841a1f`; grammars, snippets, severity, fixtures, Q14 |
| `editor-ext/phase-2` | `editor-ext/phase-1` | `1fc2699` | hover, completion, signature help, docs |
| `editor-ext/phase-3` | `editor-ext/phase-2` | this branch | Q15, requirements, this plan, the final report |

Each branch contains the ones before it, so only the last one needs a PR.

## Versions

No bumps were needed. Neither version has been released yet, and both
already describe sampler-file support, which the extensions extend:
- `vscode-laplace` **0.5.0 (unreleased)**. Its CHANGELOG has the "sampler
  extensions, experimental" section.
- `laplace-lsp` **0.2.0 (unreleased)**. Its CHANGELOG has the hover,
  completion and signature help entry, and the pin.

If 0.5.0 / 0.2.0 were published before this merges, bump to 0.6.0 / 0.3.0
and move the extension sections under the new headings.

## Order

### 1. `laplace`: push `main` (Metodi)

`git push origin main` publishes `fac7d14`. Nothing else in laplace
depends on it. CI (`sampler.yml`) runs on the push.

### 2. `laplace_tools`: move the pin to `fac7d14` (optional, Q15 step 2)

On `editor-ext/phase-3`, one commit:
- both `rev`s in `laplace-lsp/Cargo.toml` → `fac7d14…`;
- `cargo update -p laplace -p laplace-sampler-syntax`;
- in `laplace-lsp/src/sampler/features.rs`, import `init_items`,
  `init_settings`, `sampler_settings`, `InitItem` from `editor` and delete
  the `symbols::` import and its comment;
- fmt, clippy, `cargo test`, `LAPLACE_REQUIRE_CLI=1 npm test` (with the
  `laplace` CLI built at `fac7d14`).

Skipping this step is safe: the `symbols::` path exists at every commit
from `b841a1f` on.

### 3. `laplace`: release 0.3.0 (Metodi)

The items in laplace's `docs/sampler/ext-merge-plan.md` and
`docs/sampler/merge-plan.md` ("Before tagging 0.3.0") stand. Then tag
`v0.3.0`.

### 4. `laplace_tools`: pin to the tag (Q15 step 3)

```toml
laplace = { git = "https://github.com/laplace-lang/laplace", tag = "v0.3.0" }
laplace-sampler-syntax = { git = "https://github.com/laplace-lang/laplace", tag = "v0.3.0" }
```

Then `cargo update -p laplace -p laplace-sampler-syntax` and the checks.
CI reads the laplace commit from `Cargo.lock`, so the workflow needs no
change. If the tag adds sampler or editor-API changes after `fac7d14`,
rerun the Ext Phase 2 manual checklist.

### 5. `laplace_tools`: merge

1. **PR #8** (`laplace/pin-05d02d8`), or close it: `editor-ext/phase-3`
   contains it and pins a later commit anyway.
2. **Push `editor-ext/phase-3`** and open one PR to `main`. It holds
   `laplace/pin-c767226` and Ext Phases 0–3. Merge with a merge commit, not
   a squash, so the commits the phase reports cite stay in history.
3. CI (`.github/workflows/editor.yml`) must be green:
   - `lsp`: fmt, clippy, tests (164 at this branch);
   - `extension`: type check, unit (68), grammar snapshots (59) and
     `test:grammar:assert`, bundle, and snippet tests against the real CLI,
     then the VSIX build.

`editor-ext/phase-0` … `phase-2` and `laplace/pin-c767226` need no PRs of
their own.

## Before publishing to Open VSX (Metodi)

None of this is done.

- [ ] Steps 1–5 done; `main` pins `v0.3.0` (or, if the tag is not wanted
      yet, a pushed `main` commit; Cargo builds the same either way).
- [ ] `CHANGELOG.md` in `vscode-laplace` and `laplace-lsp`: "(unreleased)"
      → the date.
- [ ] Still open from the base plan: **a LICENSE file** (`package.json`
      says MIT; there is none in the repo, and `vsce` warns), and
      **`repository`** in `package.json`.
- [ ] `laplace-lsp` 0.2.0 must reach users: the extension does not bundle
      the server. With a 0.1.0 server, sampler files get highlighting and
      snippets only, as the README says.
- [ ] The extension features are labelled experimental in the README, the
      CHANGELOG and the snippet descriptions. Keep that wording until
      laplace drops the label.
- [ ] Build the VSIX from `main` (CI's `vsix` artifact or
      `npm run package`), install it in VS Code and Positron, and run the
      manual checklists of Ext Phases 1 and 2 on the installed copy.
- [ ] `.laplace` regression check on a real project: highlighting,
      colouring, `pkg::` completion, hover with `//@math`, diagnostics,
      and that typing `"` pops nothing up.
- [ ] Then `npx ovsx publish laplace-lang-0.5.0.vsix`, and tag
      `laplace_tools` if wanted.

## If something goes wrong

- **`fac7d14` needs changes before it is pushed:** amend on laplace
  `main` locally; nothing in laplace_tools refers to it yet.
- **CI fails only in the snippet tests:** CI builds the `laplace` CLI at
  the pinned commit. Check `laplace sampler check` at that commit on the
  six extension snippets (`src/test/samplerSnippets.test.ts`).
- **A grammar snapshot changes after a pin move:** the grammars do not
  depend on laplace, so it means a fixture file changed. Fixtures under
  `fixtures/sampler/laplace-sample-ext/` are copies of laplace's at
  `b841a1f`; refresh them deliberately, never by `--updateSnapshot` alone.
