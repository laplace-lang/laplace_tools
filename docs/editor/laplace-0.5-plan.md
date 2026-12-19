# laplace 0.5 support, and parameter-name hints

Branch `laplace-0.5-support`. laplace 0.5.0 adds the JAX backend (its
steps 0-9); none of its syntax was known to the editor, which was pinned to
v0.4.0. This plan brings the grammars, snippets and language server up to
0.5, and adds one feature unrelated to the release: parameter-name inlay
hints, as rust-analyzer shows them.

## Phases

0. **Build against 0.5.** Until `v0.5.0` is tagged, `laplace-lsp` builds
   against a local checkout through `laplace-lsp/.cargo/config.toml`
   (git-ignored), the override `Cargo.toml` documents. Two fixtures gained
   array capacities (0.5 warns about a growable array without one), and
   one test the new unknown-kernel message. *Done.*
1. **Grammars** (`lapkernel`, `lapsampler`), with grammar tests and
   regenerated snapshots. *Done.* The built-in function list turned out
   to be far behind (about 150 names, most older than 0.5); it is now the
   registry's, and an LSP test keeps the two equal:
   - `.lapkernel`: the backend marker `: jax` / `: jax(float32)`,
     `uses batches` (beside `uses population`), capacities
     `array[<= N] T`, the batch context (`data_size`, `batch_size`,
     `log_density_grad_batch`).
   - `.lapsampler`: `target { }` and its parts: `data { }` with
     `batch(n) { }`, `parameters { }`, `log_density` / `log_prior` /
     `log_likelihood = source::f(args);`, Stan-style declarations with
     `<lower=, upper=>`. `sgld` and `sghmc` as built-in kernel names.
2. **Language server**, sampler files:
   - completion and hover for the `target { }` parts and their keywords;
   - `sgld` / `sghmc`: completion, hover (their doc comments), settings
     (`noise`, `friction`), go-to-definition (their `.lapkernel` source,
     like the Rust built-ins' `source()`);
   - `.lapkernel`: completion and hover for the batch context inside a
     `uses batches` kernel, as for `uses population`; `: jax` /
     `uses batches` keyword hovers.
   Diagnostics need nothing: they are `laplace-sampler-syntax`'s own.
   *Done.* The doc texts, target parts and `pkg::f` lookup were added to
   laplace's editor API rather than written here.
3. **Snippets:** a target, a batched target, a JAX kernel, a batch
   kernel, a functions-only model file. Snippet tests run them through
   `laplace sampler check` as today. *Done.*
4. **Parameter-name inlay hints** (`textDocument/inlayHint`):
   - `.lapkernel`: calls of the built-ins (their registry signatures carry
     names: `normal_lpdf(y | mu, sigma)`) and of functions defined in the
     file, its package, or an imported model package.
   - `.lapsampler`: `log_density = ./m.lapkernel::f(y, mu, sigma)` and the
     other density lines, from the target file's functions.
   - `.laplace` / `.laplacelib`: calls of user functions and of
     `pkg::func(...)` (laplace's signature scanner has the names). Stan's
     own built-ins get none: the bundled list has no parameter names, and
     a wrong hint is worse than none.
   - rust-analyzer's suppression rules: no hint when the argument is
     the parameter's name (or ends with `_name` / starts with `name_`),
     for a one-parameter function whose name ends with the parameter's,
     or for a parameter whose name is one letter (or starts with `_`). Overloads: a hint only when every overload with that many
     arguments gives the same name.
   - Setting `laplace.inlayHints.parameterNames`: `all` (default),
     `literals` (only for literal arguments) or `none`.
   *Done.* One rule beyond rust-analyzer: a hint is also left out when the
   parameter is the argument's name with a part added (`move(q)` for
   `q_new`), which otherwise repeated on every `move` of a kernel. The
   setting is applied by the extension's middleware on a `data.literal`
   mark the server puts on each hint, so the server needs no
   configuration.
5. **Release.** CHANGELOGs, READMEs, extension 0.6.0 and LSP 0.3.0
   (*done*); then,
   after laplace is pushed and tagged `v0.5.0` (asked first), the pin moves
   to the tag and the local override goes. *Done:* `v0.5.0` is
   `d7604e3`, and `Cargo.lock` pins it.
