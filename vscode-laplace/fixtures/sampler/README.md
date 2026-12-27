# Sampler fixtures

Grammar snapshot fixtures for `.lapis` and `.lapsampler`
(`npm run test:grammar`). The real files are copied here, so the tests don't
depend on sibling checkouts:

| Folder | Source | Commit |
| --- | --- | --- |
| `laplace-sample/` | `laplace` repo: `laplace-sample/kernels/*.lapis`, `laplace-sample/tests/fixtures/broken_mala.lapis`, `laplace-sample/tests/targets/*.lapsampler` | `b2c481f` |
| `laplace-langevin/` | `laplace-langevin` repo: `kernels/*.lapis` | `0650f56` |
| `coverage/` | Written for these tests: every token class in each grammar (`docs/editor/phase-0-report.md` §0.2) | — |
| `laplace-sample-ext/` | `laplace` repo: the kernels and samplers the sampler extensions added under `laplace-sample/tests/fixtures/` (A1–C4), same subfolders | `b841a1f` |
| `coverage-ext/` | Written for these tests: every extension token the copies don't use (`docs/editor/ext-phase-0-report.md` §0.2), the population names as plain identifiers in an ordinary kernel, and a split `uses population` header | — |
| `laplace-07/` | `ops07.lapis` from the `laplace` repo (`laplace-sample/tests/fixtures/`); the `schools` pair written for these tests: the constrained target parameters | `8ebbbba` |

The copies were renamed from `.lapkernel` to `.lapis` with laplace 0.7.

`coverage/*.lapis` pass `laplace sampler check`. `coverage/coverage.lapsampler`
parses, but on purpose it names a package and local files that don't exist
here, and uses `on(...)`, which is refused inside a kernel line.

**Path changes in the copies**, so that every sampler here checks:
- `laplace-sample/hybrid_simplex.lapsampler` names `./mala.lapis` (its
  sibling copy) instead of `./../../kernels/mala.lapis`;
- `laplace-sample-ext/population/rwm_ordinary.lapsampler` names
  `../../laplace-sample/rwm.lapis` instead of
  `../../../kernels/rwm.lapis`.

Every `.lapis` and `.lapsampler` under `laplace-sample/`,
`laplace-sample-ext/` and `coverage-ext/` passes `laplace sampler check`;
the LSP test `every_working_fixture_has_no_diagnostics` enforces it.

The assertions that the population names are coloured only inside a
`uses population` kernel are in `../../grammar-tests/` (`npm run
test:grammar:assert`).

After a grammar change, run `npm run test:grammar:update` and review the
`.snap` diff.
