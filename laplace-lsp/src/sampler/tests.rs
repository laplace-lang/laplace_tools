//! Each case is a small kernel or sampler broken in one way, with the exact
//! LSP diagnostics it must get: range (0-based, UTF-16) and message. The
//! messages are the checker's own (`laplace_sampler_syntax::editor`); what
//! is tested here is where they land.

use super::*;

/// A kernel that checks. The cases below each break it in one place.
const KERNEL: &str = "kernel k {
  tuning {
    real<lower=0> eps = 1 @adapt(step_size, target_accept = 0.574);
  }
  step {
    vector[dim] q_new = q + eps * std_normal_rng(dim);
    propose(q_new, 0);
  }
}
";

/// `KERNEL` with `from` replaced by `to`.
fn kernel(from: &str, to: &str) -> String {
    assert!(KERNEL.contains(from), "{from}");
    KERNEL.replacen(from, to, 1)
}

/// (start line, start character, end line, end character, message).
type Expected<'a> = (u32, u32, u32, u32, &'a str);

fn found(ds: &[Diagnostic]) -> Vec<(u32, u32, u32, u32, String)> {
    ds.iter()
        .map(|d| {
            let r = d.range;
            (
                r.start.line,
                r.start.character,
                r.end.line,
                r.end.character,
                d.message.clone(),
            )
        })
        .collect()
}

fn assert_diagnostics(ds: &[Diagnostic], expected: &[Expected]) {
    let want: Vec<(u32, u32, u32, u32, String)> = expected
        .iter()
        .map(|&(a, b, c, d, m)| (a, b, c, d, m.to_string()))
        .collect();
    assert_eq!(found(ds), want);
    for d in ds {
        assert_eq!(d.severity, Some(DiagnosticSeverity::ERROR));
        assert_eq!(d.source.as_deref(), Some(SOURCE));
    }
}

fn check_kernel(src: &str) -> Vec<Diagnostic> {
    diagnostics(Language::Kernel, Path::new("/p/k.lapkernel"), src)
}

// ---- .lapkernel ---------------------------------------------------------------

#[test]
fn a_kernel_that_checks_has_no_diagnostics() {
    assert_diagnostics(&check_kernel(KERNEL), &[]);
}

#[test]
fn the_shipped_kernels_have_no_diagnostics() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../vscode-laplace/fixtures/sampler"
    );
    for name in [
        "laplace-sample/mala.lapkernel",
        "laplace-sample/rwm.lapkernel",
        "laplace-langevin/mala.lapkernel",
        "laplace-langevin/barker.lapkernel",
    ] {
        let path = Path::new(dir).join(name);
        let src = std::fs::read_to_string(&path).unwrap();
        assert_diagnostics(&diagnostics(Language::Kernel, &path, &src), &[]);
    }
}

/// Every `.lapkernel` and `.lapsampler` under `dir`, sorted.
fn sampler_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(sampler_files(&p));
        } else if matches!(
            p.extension().and_then(|x| x.to_str()),
            Some("lapkernel" | "lapsampler")
        ) {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// The fixture folders whose files are real, working kernels and samplers
/// (`coverage/` is excluded: it names packages and files that don't exist
/// on purpose). A copied sampler whose relative path no longer resolves
/// fails here (laplace Q38).
#[test]
fn every_working_fixture_has_no_diagnostics() {
    let root = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../vscode-laplace/fixtures/sampler"
    ));
    let mut n = 0;
    for folder in [
        "laplace-sample",
        "laplace-sample-ext",
        "coverage-ext",
        "laplace-jax",
    ] {
        for path in sampler_files(&root.join(folder)) {
            let src = std::fs::read_to_string(&path).unwrap();
            let language = if path.extension().unwrap() == "lapkernel" {
                Language::Kernel
            } else {
                Language::Sampler
            };
            let ds = diagnostics(language, &path, &src);
            assert!(ds.is_empty(), "{}: {:?}", path.display(), found(&ds));
            n += 1;
        }
    }
    assert!(n >= 47, "only {n} fixture files found");
}

#[test]
fn a_syntax_error_marks_the_token_it_stopped_at() {
    assert_diagnostics(
        &check_kernel(&kernel("propose(q_new, 0);", "propose(q_new, 0)")),
        // laplace 0.6 (rough edge 63) points at the line missing its `;`
        // rather than at the token after it.
        &[(
            6,
            20,
            6,
            21,
            "syntax error: missing `;` at the end of this line",
        )],
    );
}

#[test]
fn a_syntax_error_at_the_end_of_the_file_is_at_its_end() {
    assert_diagnostics(
        &check_kernel("kernel k {\n  step {\n"),
        &[(2, 0, 2, 0, "syntax error: expected a statement")],
    );
}

#[test]
fn unknown_names_and_functions_mark_the_name() {
    assert_diagnostics(
        &check_kernel(&kernel("q + eps", "q + nope")),
        &[(5, 28, 5, 32, "unknown name `nope`")],
    );
    assert_diagnostics(
        &check_kernel(&kernel("std_normal_rng(dim)", "foo(dim)")),
        &[(5, 34, 5, 37, "unknown function `foo`")],
    );
}

#[test]
fn break_and_continue_are_statements() {
    // Inside loops, nested and `while (1)`: no diagnostics.
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);",
            "    for (i in 1:dim) {\n      for (j in 1:dim) {\n        if (j > i) break;\n        continue;\n      }\n    }\n    while (1) { break; }\n    propose(q_new, 0);",
        )),
        &[],
    );
    // Outside a loop: the checker's message, on the keyword.
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);",
            "    break;\n    propose(q_new, 0);",
        )),
        &[(
            6,
            4,
            6,
            9,
            "`break` is only allowed inside a `for` or `while` loop",
        )],
    );
}

#[test]
fn a_kernel_without_a_step_block() {
    assert_diagnostics(
        &check_kernel("kernel k {\n  tuning {\n    real eps = 1;\n  }\n}\n"),
        &[(0, 0, 0, 6, "kernel `k` has no `step { }` block")],
    );
}

#[test]
fn adapt_tags() {
    assert_diagnostics(
        &check_kernel(&kernel(
            "@adapt(step_size, target_accept = 0.574)",
            "@adapt(stepsize)",
        )),
        &[(
            2,
            26,
            2,
            32,
            "unknown @adapt tag `stepsize`: expected step_size, metric or trajectory_length",
        )],
    );
    assert_diagnostics(
        &check_kernel(&kernel("0.574", "1.5")),
        &[(
            2,
            60,
            2,
            63,
            "target_accept must be a number strictly between 0 and 1",
        )],
    );
}

#[test]
fn type_errors_mark_each_place() {
    assert_diagnostics(
        &check_kernel(&kernel("vector[dim] q_new = q", "int q_new = q")),
        &[
            (5, 16, 5, 17, "`q_new` is int, but this is vector"),
            (
                6,
                4,
                6,
                11,
                "propose: expected propose(vector[dim] q_new, real log_correction), got (int, int)",
            ),
        ],
    );
    assert_diagnostics(
        &check_kernel(&kernel(
            "eps * std_normal_rng(dim)",
            "q * std_normal_rng(dim)",
        )),
        &[(
            5,
            28,
            5,
            29,
            "vector * vector is not defined; use .* (elementwise) or dot_product(a, b)",
        )],
    );
    assert_diagnostics(
        &check_kernel(&kernel(
            "propose(q_new, 0);",
            "propose(q_new, normal_lpdf(q_new, 0, 1));",
        )),
        &[(
            6,
            19,
            6,
            30,
            "write normal_lpdf(y | ...): the outcome is separated by `|`, as in Stan",
        )],
    );
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);\n",
            "    sum(q_new);\n    propose(q_new, 0);\n",
        )),
        &[(6, 4, 6, 7, "the real returned by `sum(...)` is not used")],
    );
}

#[test]
fn every_step_ends_in_exactly_one_terminal() {
    const NEVER: &str = "step { } never calls propose()/move(): every step must end in exactly one";
    assert_diagnostics(
        &check_kernel(&kernel("    propose(q_new, 0);\n", "")),
        &[(4, 7, 4, 8, NEVER)],
    );
    assert_diagnostics(
        &check_kernel(&kernel("    propose(q_new, 0);\n", "    return 1;\n")),
        &[
            (4, 7, 4, 8, NEVER),
            (
                6,
                4,
                6,
                10,
                "`return` is only allowed in functions; a step ends with propose()/move()",
            ),
        ],
    );
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);\n",
            "    for (i in 1:2) {\n      propose(q_new, 0);\n    }\n",
        )),
        &[
            (4, 7, 4, 8, NEVER),
            (
                7,
                6,
                7,
                13,
                "propose()/move() inside a loop: a step must end in exactly one, on every path",
            ),
        ],
    );
}

#[test]
fn built_ins_cannot_be_assigned_or_redeclared() {
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);\n",
            "    q = q_new;\n    propose(q_new, 0);\n",
        )),
        &[(6, 4, 6, 5, "`q` is a built-in and cannot be assigned")],
    );
    assert_diagnostics(
        &check_kernel(&kernel("vector[dim] q_new = q +", "vector[dim] grad = q +")),
        &[
            (5, 4, 5, 10, "`grad` is a built-in and cannot be redeclared"),
            (6, 12, 6, 17, "unknown name `q_new`"),
        ],
    );
}

#[test]
fn columns_after_a_character_outside_the_bmp_count_utf16_units() {
    // `𝜎` is one character to the checker (column 37, 1-based) and two
    // UTF-16 code units to the editor.
    let src = kernel("q + eps", "q + /* 𝜎 */ nope");
    let ds = check_kernel(&src);
    assert_diagnostics(&ds, &[(5, 37, 5, 41, "unknown name `nope`")]);
    let line = src.lines().nth(5).unwrap();
    let units: Vec<u16> = line.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[37..41]).unwrap(), "nope");
}

// ---- .lapsampler --------------------------------------------------------------

/// A directory with a kernel that checks, one with nothing to adapt and one
/// with two errors.
fn kernels_dir() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("good.lapkernel"), KERNEL).unwrap();
    std::fs::write(
        dir.join("plain.lapkernel"),
        KERNEL.replace(" @adapt(step_size, target_accept = 0.574)", ""),
    )
    .unwrap();
    std::fs::write(
        dir.join("broken.lapkernel"),
        kernel("q + eps", "q + nope").replace(
            "    propose(q_new, 0);",
            "    sum(q_new);\n    propose(q_new, 0);",
        ),
    )
    .unwrap();
    tmp
}

fn sampler(kernel_line: &str) -> String {
    format!("sampler s {{\n  kernel {{\n    {kernel_line}\n  }}\n}}\n")
}

fn check_sampler(dir: &Path, src: &str) -> Vec<Diagnostic> {
    diagnostics(Language::Sampler, &dir.join("s.lapsampler"), src)
}

#[test]
fn a_sampler_that_checks_has_no_diagnostics() {
    let tmp = kernels_dir();
    for line in [
        "rest : nuts()",
        "rest : adapt(./good.lapkernel)",
        "rest : seq(mala(step_size = 1e-2), adapt(rwm()))",
    ] {
        assert_diagnostics(&check_sampler(tmp.path(), &sampler(line)), &[]);
    }
}

#[test]
fn built_in_kernels_and_their_settings() {
    let tmp = kernels_dir();
    assert_diagnostics(
        &check_sampler(tmp.path(), &sampler("rest : nutz()")),
        &[(
            2,
            11,
            2,
            15,
            "unknown kernel `nutz`: the built-in kernels are nuts, rwm, mala and hmc, demc and demcz for a population (and sgld and sghmc on the JAX backend); a local kernel is a path such as ./kernels/nutz.lapkernel; a library kernel is <package>::nutz",
        )],
    );
    assert_diagnostics(
        &check_sampler(tmp.path(), &sampler("rest : nuts(step_sise = 0.1)")),
        &[(
            2,
            16,
            2,
            25,
            "nuts() has no setting `step_sise`; its settings are: step_size, target_accept, max_depth",
        )],
    );
    assert_diagnostics(
        &check_sampler(tmp.path(), &sampler("rest : nuts(max_depth = 0.5)")),
        &[(
            2,
            11,
            2,
            15,
            "nuts(): max_depth: `0.5` is not a whole number",
        )],
    );
}

#[test]
fn a_syntax_error() {
    let tmp = kernels_dir();
    assert_diagnostics(
        &check_sampler(tmp.path(), &sampler("rest nuts()")),
        &[(
            2,
            4,
            2,
            8,
            "syntax error: expected a kernel line (`block(...) : kernel` or `rest : kernel`)",
        )],
    );
}

#[test]
fn a_missing_local_kernel_marks_its_path() {
    let tmp = kernels_dir();
    let ds = check_sampler(tmp.path(), &sampler("rest : ./nope.lapkernel"));
    assert_eq!(ds.len(), 1, "{ds:#?}");
    let r = ds[0].range;
    assert_eq!(
        (r.start.line, r.start.character, r.end.character),
        (2, 11, 27)
    );
    let path = tmp.path().join("./nope.lapkernel");
    assert!(
        ds[0]
            .message
            .starts_with(&format!("cannot read {}: ", path.display())),
        "{}",
        ds[0].message
    );
}

#[test]
fn a_local_kernel_that_does_not_check_links_to_each_of_its_errors() {
    let tmp = kernels_dir();
    // The checker names it as the sampler's directory joined with the path
    // as written.
    let broken = tmp.path().join("./broken.lapkernel");
    let ds = check_sampler(tmp.path(), &sampler("rest : ./broken.lapkernel"));
    let message = format!(
        "./broken.lapkernel does not check:\n  {b}:6:29: unknown name `nope`\n  {b}:7:5: the real returned by `sum(...)` is not used",
        b = broken.display()
    );
    assert_diagnostics(&ds, &[(2, 11, 2, 29, &message)]);

    let related = ds[0].related_information.clone().unwrap();
    let uri = Url::from_file_path(&broken).unwrap();
    let got: Vec<(Url, Range, String)> = related
        .into_iter()
        .map(|r| (r.location.uri, r.location.range, r.message))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                uri.clone(),
                Range::new(Position::new(5, 28), Position::new(5, 32)),
                "unknown name `nope`".to_string()
            ),
            (
                uri,
                Range::new(Position::new(6, 4), Position::new(6, 7)),
                "the real returned by `sum(...)` is not used".to_string()
            ),
        ]
    );
}

#[test]
fn adapt_needs_something_to_adapt() {
    let tmp = kernels_dir();
    assert_diagnostics(
        &check_sampler(tmp.path(), &sampler("rest : adapt(./plain.lapkernel)")),
        &[(
            2,
            11,
            2,
            16,
            "adapt(): ./plain.lapkernel has nothing to adapt: tag its step size @adapt(step_size, target_accept = ...) and/or its inverse metric @adapt(metric)",
        )],
    );
}

#[test]
fn an_import_outside_a_project_says_there_is_no_lockfile() {
    let tmp = kernels_dir();
    let src = "sampler s {\n  library { import langevin }\n  kernel {\n    rest : langevin::mala\n  }\n}\n";
    let message = format!(
        "`import langevin`: there is no laplace.lock in {} -- run from the project directory; add it with `laplace add langevin --path <dir>` (or `--git <url> --tag <tag>`)",
        tmp.path().display()
    );
    assert_diagnostics(&check_sampler(tmp.path(), src), &[(1, 12, 1, 18, &message)]);
}

#[test]
fn the_project_is_the_nearest_directory_with_a_lockfile() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let nested = root.join("samplers/deep");
    std::fs::create_dir_all(&nested).unwrap();
    assert_eq!(project_for(&nested).dir, nested);
    laplace::resolve::lockfile::write_lockfile(
        &root.join("laplace.lock"),
        &laplace::resolve::lockfile::Lockfile::default(),
    )
    .unwrap();
    assert_eq!(project_for(&nested).dir, root);

    // So an import is looked up in that lockfile, and is not in it.
    let src = "sampler s {\n  library { import langevin }\n  kernel {\n    rest : langevin::mala\n  }\n}\n";
    let ds = check_sampler(&nested, src);
    assert_eq!(ds.len(), 1, "{ds:#?}");
    assert!(
        !ds[0].message.contains("there is no laplace.lock"),
        "{}",
        ds[0].message
    );
}

#[test]
fn sampler_columns_count_utf16_units_too() {
    let tmp = kernels_dir();
    let src = "// 𝜎\nsampler s {\n  kernel {\n    rest : /*𝜎𝜎*/ nutz()\n  }\n}\n";
    let ds = check_sampler(tmp.path(), src);
    assert_eq!(ds.len(), 1, "{ds:#?}");
    let r = ds[0].range;
    assert_eq!(
        (r.start.line, r.start.character, r.end.character),
        (3, 20, 24)
    );
}

// ---- routing and ranges ------------------------------------------------------

#[test]
fn only_the_two_sampler_extensions_are_routed_here() {
    let lang = |p: &str| Language::for_path(Path::new(p));
    assert_eq!(lang("/m/k.lapkernel"), Some(Language::Kernel));
    assert_eq!(lang("/m/s.lapsampler"), Some(Language::Sampler));
    assert_eq!(lang("/m/model.laplace"), None);
    assert_eq!(lang("/m/stats.laplacelib"), None);
    assert_eq!(lang("/m/README"), None);
    let untitled = Url::parse("untitled:Untitled-1").unwrap();
    assert_eq!(Language::for_uri(&untitled), None);
}

#[test]
fn token_ranges() {
    let r = |src: &str, line, col| {
        let r = token_range(src, line, col);
        (r.start.line, r.start.character, r.end.character)
    };
    let src = "a : langevin::mala(eps = -1.5E+1, x = .5)\nb : ../k/x.lapkernel(1)\r\nend";
    assert_eq!(r(src, 1, 5), (0, 4, 18), "pkg::name");
    assert_eq!(r(src, 1, 26), (0, 25, 32), "signed exponent");
    assert_eq!(r(src, 1, 39), (0, 38, 40), ".5");
    assert_eq!(r(src, 1, 19), (0, 18, 19), "punctuation is one character");
    assert_eq!(r(src, 2, 5), (1, 4, 20), "a path, up to `(`");
    assert_eq!(r(src, 2, 99), (1, 22, 23), "past the end of a CRLF line");
    assert_eq!(r(src, 9, 1), (2, 2, 3), "past the last line");
    assert_eq!(r("@adapt(m)", 1, 1), (0, 0, 6), "@adapt");
    assert_eq!(r("x // c", 1, 3), (0, 2, 3), "a comment is not a path");
    assert_eq!(token_range(src, 0, 0), Range::default(), "the whole file");
}

#[test]
fn a_diagnostic_in_another_file_stays_at_the_top_with_its_location() {
    let d = editor::Diagnostic {
        file: "other.lapkernel".into(),
        line: 3,
        column: 4,
        severity: Severity::Error,
        message: "oops".into(),
    };
    let lsp = to_lsp("x\n", "/p/s.lapsampler", &d);
    assert_eq!(lsp.range, Range::default());
    assert_eq!(lsp.message, "other.lapkernel:3:4: oops");
}

#[test]
fn step_size_adaptation_needs_a_target() {
    assert_diagnostics(
        &check_kernel(&kernel(
            "@adapt(step_size, target_accept = 0.574)",
            "@adapt(step_size)",
        )),
        &[(
            2,
            26,
            2,
            32,
            "@adapt(step_size) needs the kernel's objective: a default acceptance target, e.g. @adapt(step_size, target_accept = 0.574) (adapt(k, target_accept = ...) in a .lapsampler can override it), or a statistic the step reports, @adapt(step_size, stat = \"name\", target = x, increases = true|false)",
        )],
    );
}

#[test]
fn a_terminal_missing_on_one_path() {
    assert_diagnostics(
        &check_kernel(&kernel(
            "    propose(q_new, 0);\n",
            "    if (eps > 1) {\n      propose(q_new, 0);\n    }\n",
        )),
        &[(
            4,
            7,
            4,
            8,
            "some path through step { } ends without propose()/move()",
        )],
    );
}

// ---- Severity (extensions): warnings are warnings --------------------------
//
// Since the sampler extensions, the checker returns warnings for files that
// check (A4: an unguarded @warmup write; C2: a shared archive nobody reads,
// or read without one). They must reach the editor as warnings, never as
// errors, and a warning in a kernel must not make a sampler that uses it
// fail.

/// `KERNEL` with a @warmup counter, written in `step` as `write`.
fn warmup_kernel(write: &str) -> String {
    KERNEL.replace(
        "  step {\n",
        &format!("  state {{\n    real seen = 0 @warmup;\n  }}\n  step {{\n    {write}\n"),
    )
}

/// Every diagnostic is a warning from the checker; their messages.
fn warnings_only(ds: &[Diagnostic]) -> Vec<String> {
    for d in ds {
        assert_eq!(d.severity, Some(DiagnosticSeverity::WARNING), "{d:?}");
        assert_eq!(d.source.as_deref(), Some(SOURCE));
    }
    ds.iter().map(|d| d.message.clone()).collect()
}

#[test]
fn an_unguarded_warmup_write_is_a_warning_not_an_error() {
    let ds = check_kernel(&warmup_kernel("seen += 1;"));
    let ms = warnings_only(&ds);
    assert_eq!(ms.len(), 1, "{ms:?}");
    assert!(
        ms[0].starts_with("`seen` is a @warmup field written outside `if (is_warmup)`"),
        "{}",
        ms[0]
    );
    // The squiggle is on the written name, line 8 (0-based) after the
    // tuning and state blocks: `    seen += 1;`.
    let r = ds[0].range;
    assert_eq!(
        (r.start.line, r.start.character, r.end.line, r.end.character),
        (8, 4, 8, 8)
    );
}

#[test]
fn a_guarded_warmup_write_has_no_diagnostics() {
    assert_diagnostics(
        &check_kernel(&warmup_kernel("if (is_warmup) {\n      seen += 1;\n    }")),
        &[],
    );
}

#[test]
fn a_sampler_using_a_kernel_that_only_warns_has_no_error() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("warm.lapkernel"),
        warmup_kernel("seen += 1;"),
    )
    .unwrap();
    let ds = check_sampler(tmp.path(), &sampler("rest : adapt(./warm.lapkernel)"));
    assert!(
        ds.iter()
            .all(|d| d.severity != Some(DiagnosticSeverity::ERROR)),
        "{ds:?}"
    );
}

/// A DE-MC population kernel reading `others`, or `shared_archive` too.
fn population_kernel(reads_archive: bool) -> String {
    let jump = if reads_archive {
        "col(shared_archive, 1) - col(others, 1)"
    } else {
        "col(others, 2) - col(others, 1)"
    };
    format!(
        "kernel pop uses population {{\n  tuning {{\n    real<lower=0> s = 1 @adapt(step_size, target_accept = 0.25);\n  }}\n  step {{\n    propose(q + s * ({jump}), 0);\n  }}\n}}\n"
    )
}

#[test]
fn population_archive_mismatches_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("demc.lapkernel"), population_kernel(false)).unwrap();
    std::fs::write(tmp.path().join("demcz.lapkernel"), population_kernel(true)).unwrap();
    let src = |kernel: &str, archive: &str| {
        format!(
            "sampler s {{\n  kernel {{\n    rest : adapt(./{kernel}.lapkernel)\n  }}\n  population {{\n    size = 32;\n{archive}  }}\n}}\n"
        )
    };
    let archive = "    shared_archive {\n      initial = 100;\n    }\n";

    // An archive no kernel reads: it runs, and costs memory.
    let ds = check_sampler(tmp.path(), &src("demc", archive));
    let ms = warnings_only(&ds);
    assert_eq!(ms.len(), 1, "{ms:?}");
    assert!(
        ms[0].contains("no kernel reads `shared_archive`"),
        "{}",
        ms[0]
    );

    // A kernel reading shared_archive with no archive declared: an error
    // since laplace 0.6, as there is nothing for it to read.
    let ds = check_sampler(tmp.path(), &src("demcz", ""));
    assert_eq!(ds.len(), 1, "{ds:?}");
    assert_eq!(ds[0].severity, Some(DiagnosticSeverity::ERROR));
    assert!(
        ds[0].message.contains("reads `shared_archive`"),
        "{}",
        ds[0].message
    );

    // Both matched: nothing to say.
    assert_diagnostics(&check_sampler(tmp.path(), &src("demcz", archive)), &[]);
    assert_diagnostics(&check_sampler(tmp.path(), &src("demc", "")), &[]);
}

/// The names one alternation rule of the `.lapkernel` grammar colours:
/// the `\b(a|b|c)\b` group of `repository.<rule>.match`.
fn grammar_names(rule: &str) -> Vec<String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../vscode-laplace/syntaxes/lapkernel.tmLanguage.json"
    );
    let g: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let m = g["repository"][rule]["match"]
        .as_str()
        .unwrap_or_else(|| panic!("no rule {rule}"));
    let open = m.find("\\b(").unwrap_or_else(|| panic!("{rule}: {m}")) + 3;
    let close = open + m[open..].find(')').unwrap();
    m[open..close].split('|').map(str::to_string).collect()
}

/// The grammar colours exactly the registry's built-ins, so a function
/// added to laplace cannot go uncoloured (it did between 0.4 and 0.5).
#[test]
fn the_kernel_grammar_colours_every_built_in() {
    use laplace_sampler_syntax::symbols::{batch_builtins, BuiltinKind};
    let mut functions = grammar_names("builtin-functions");
    functions.extend(grammar_names("context-functions"));
    let terminals = grammar_names("terminals");
    let values = grammar_names("context-values");
    let mut missing = vec![];
    let mut seen = vec![];
    for b in laplace_sampler_syntax::editor::builtins() {
        let list = match b.kind {
            BuiltinKind::Value => &values,
            BuiltinKind::Function => &functions,
            BuiltinKind::Terminal => &terminals,
        };
        if !list.iter().any(|n| n == b.name) {
            missing.push(b.name);
        }
        seen.push(b.name);
    }
    let extra: Vec<&String> = functions
        .iter()
        .chain(&terminals)
        .chain(&values)
        .filter(|n| !seen.contains(&n.as_str()))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing {missing:?}, not built-ins {extra:?}"
    );
    // The batch context: coloured only in a `uses batches` kernel.
    let batch = grammar_names("batch-context");
    let want: Vec<&str> = batch_builtins().iter().map(|b| b.name).collect();
    assert_eq!(batch, want);
}
