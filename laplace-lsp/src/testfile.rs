//! `.laplacetest` files: a library's tests (`<package>/tests/*.laplacetest`,
//! laplace 0.4).
//!
//! Diagnostics are what `laplace test --no-run` reports, computed on the
//! open buffer instead of the file on disk: the compiler's own parser
//! (`laplace::parser::laplacetest`), then the test program built exactly as
//! `laplace test` builds it (`laplace::testing::build_program`: the package
//! loaded from its directory, its dependencies from its own `laplace.lock`),
//! then -- when a `stanc` is found -- `stanc` on that program, with each
//! error mapped back to its line in the test file through
//! `TestProgram::locate`. Nothing is written to disk and CmdStan is never
//! run: running tests stays `laplace test`'s job.
//!
//! Completion, hover and go-to-definition know the package under test,
//! which is not in any lock: a test calls `<package>::<function>` for the
//! package whose `tests/` directory it lives in.

use std::path::{Path, PathBuf};

use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Diagnostic, DiagnosticSeverity, Documentation,
    MarkupContent, MarkupKind, NumberOrString, Range as LspRange, Url,
};

use laplace::codegen::InstalledPackage;
use laplace::manifest::PackageManifest;
use laplace::parser::laplacetest::{self, LAPLACETEST_EXTENSION};
use laplace::parser::signatures::FunctionSig;
use laplace::resolve::lockfile::{read_lockfile, LockedPackage};
use laplace::testing::{self, ProgramInputs, TestError, TestSource, TESTS_DIR};
use laplace::validate::{parse_stanc_output, StancSeverity};

use crate::position::{line_starts, offset_to_position};

/// The `source` of every diagnostic this module produces, except those
/// from `stanc` itself.
pub const SOURCE: &str = "laplace test";

/// Stable `Diagnostic::code` values.
pub mod code {
    /// The file does not parse as a `.laplacetest` (or breaks a naming
    /// rule: `__`, an unknown `@` word).
    pub const SYNTAX: &str = "test-syntax";
    /// The file is not in a package's `tests/` directory, so `laplace test`
    /// never runs it.
    pub const NOT_IN_PACKAGE: &str = "test-not-in-package";
    /// The package under test, or one of its dependencies, cannot be
    /// loaded.
    pub const PACKAGE: &str = "test-package";
    /// `laplace test` would refuse the tests: a duplicate name, an import
    /// the package does not declare, a call to a private function, ...
    pub const PROGRAM: &str = "test-program";
}

/// The four assertions, with their signatures and what makes them pass.
/// The semantics are laplace's (`laplace::testing::assertions`), stated
/// independently of Stan.
pub const ASSERTIONS: &[(&str, &str, &str)] = &[
    (
        "expect_true",
        "expect_true(int condition)",
        "Passes when `condition` is non-zero.",
    ),
    (
        "expect_eq",
        "expect_eq(int a, int b)",
        "Passes when the integers `a` and `b` are equal.",
    ),
    (
        "expect_near",
        "expect_near(a, b, real tol)",
        "Passes when `a == b` (so `+inf` equals `+inf`), or when both are finite and \
         `|a - b| <= tol`.\n\nAlso takes `vector`, `row_vector`, `matrix` and real arrays, \
         element by element; a size or shape mismatch fails. NaN never passes, not even \
         against NaN.",
    ),
    (
        "expect_rel_near",
        "expect_rel_near(a, b, real tol)",
        "Like `expect_near`, with `|a - b| <= tol * max(|a|, |b|)`: a relative \
         tolerance, for values that span magnitudes.\n\nAlso takes `vector`, \
         `row_vector`, `matrix` and real arrays, element by element. NaN never passes.",
    ),
];

pub fn is_test_file(uri: &Url) -> bool {
    uri.to_file_path().is_ok_and(|p| is_test_path(&p))
}

pub fn is_test_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(LAPLACETEST_EXTENSION)
}

/// The package a test file belongs to: `<dir>/tests/<file>.laplacetest`
/// where `<dir>/laplace.toml` exists. Returns the package directory and
/// the file's name as `laplace test` reports it (`tests/<file>`).
pub fn package_of(path: &Path) -> Option<(PathBuf, String)> {
    let tests_dir = path.parent()?;
    if tests_dir.file_name()?.to_str()? != TESTS_DIR {
        return None;
    }
    let package_dir = tests_dir.parent()?;
    if !package_dir.join("laplace.toml").is_file() {
        return None;
    }
    let file = format!("{TESTS_DIR}/{}", path.file_name()?.to_string_lossy());
    Some((package_dir.to_path_buf(), file))
}

/// The package under test, loaded the way `laplace test` loads it.
pub struct UnderTest {
    pub dir: PathBuf,
    /// This file, as `tests/<file>`.
    pub file: String,
    pub manifest: PackageManifest,
    pub package: InstalledPackage,
}

pub fn load_under_test(path: &Path) -> Result<Option<UnderTest>, String> {
    let Some((dir, file)) = package_of(path) else {
        return Ok(None);
    };
    let manifest = laplace::manifest::read_package_manifest(&dir.join("laplace.toml"))
        .map_err(|e| format!("the package's laplace.toml: {e}"))?;
    let package = laplace::package::load_with_manifest(&dir, &manifest.name, &manifest)
        .map_err(|e| format!("the package `{}` does not load: {e}", manifest.name))?;
    Ok(Some(UnderTest {
        dir,
        file,
        manifest,
        package,
    }))
}

// -- diagnostics -----------------------------------------------------------

pub fn diagnostics(
    path: &Path,
    text: &str,
    cache_root: &Path,
    stanc: Option<&Path>,
) -> Vec<Diagnostic> {
    let starts = line_starts(text);
    let at = |offset: usize, len: usize, severity, code: &str, message: String| {
        make(text, &starts, offset..offset + len, severity, code, message)
    };

    // The file on its own: what `laplace test` checks first, whatever the
    // package. A file outside a package still gets these.
    let parsed = match laplacetest::parse(text) {
        Ok(parsed) => parsed,
        Err(e) => {
            return vec![at(
                e.offset,
                token_len(text, e.offset),
                DiagnosticSeverity::ERROR,
                code::SYNTAX,
                with_help(&e.message, e.help.as_deref()),
            )]
        }
    };
    if let Err(e) = laplace::parser::identifiers::check_identifiers(text) {
        return vec![at(
            e.offset,
            e.identifier.len(),
            DiagnosticSeverity::ERROR,
            code::SYNTAX,
            with_help(&e.to_string(), Some(&e.help())),
        )];
    }
    if let Err(e) = laplace::parser::directives::check_directives(text) {
        return vec![at(
            e.offset,
            1 + e.word.len(),
            DiagnosticSeverity::ERROR,
            code::SYNTAX,
            with_help(&e.to_string(), Some(&e.help())),
        )];
    }

    let under_test = match load_under_test(path) {
        Ok(Some(u)) => u,
        Ok(None) => {
            return vec![at(
                0,
                0,
                DiagnosticSeverity::WARNING,
                code::NOT_IN_PACKAGE,
                "`laplace test` runs only the `tests/*.laplacetest` files of a package (the \
                 directory with its laplace.toml), so it will never run this file"
                    .to_string(),
            )]
        }
        Err(message) => {
            return vec![at(0, 0, DiagnosticSeverity::ERROR, code::PACKAGE, message)];
        }
    };
    if under_test.manifest.kind.is_kernels() {
        return vec![at(
            0,
            0,
            DiagnosticSeverity::WARNING,
            code::PACKAGE,
            format!(
                "`{}` is a kernel package: its kernels are tested with `laplace sampler test`, \
                 and `laplace test` does not run .laplacetest files for it",
                under_test.manifest.name
            ),
        )];
    }

    // Every test file of the package, with this one taken from the buffer.
    // Test names are unique across files, so the others matter; one that
    // does not parse is left out here (its own diagnostics say why).
    let declared: Vec<String> = under_test.manifest.dependencies.keys().cloned().collect();
    // Before dependencies are loaded, as `testing::prepare` does: an import
    // the package does not declare is fixed in laplace.toml, not the lock.
    let name = &under_test.manifest.name;
    let undeclared: Vec<Diagnostic> = parsed
        .imports
        .iter()
        .filter(|i| &i.name != name && !declared.contains(&i.name))
        .map(|i| {
            let offset = text
                .find(&format!("import {}", i.name))
                .map_or(0, |o| o + "import ".len());
            at(
                offset,
                i.name.len(),
                DiagnosticSeverity::ERROR,
                code::PROGRAM,
                format!(
                    "a test may import only `{name}`'s own dependencies, and `{}` is not one\n  \
                     help: add `{}` to [dependencies] in `{name}`'s laplace.toml",
                    i.name, i.name
                ),
            )
        })
        .collect();
    if !undeclared.is_empty() {
        return undeclared;
    }
    let sources = sources_with_buffer(&under_test, text, parsed);
    let dependencies = match load_dependencies(&under_test, &sources, cache_root) {
        Ok(deps) => deps,
        Err(message) => {
            return vec![at(0, 0, DiagnosticSeverity::ERROR, code::PACKAGE, message)];
        }
    };

    let program = match testing::build_program(ProgramInputs {
        package: &under_test.package,
        declared_dependencies: &declared,
        dependencies: &dependencies,
        sources: &sources,
        filter: None,
    }) {
        Ok((program, _coverage)) => program,
        Err(TestError::At {
            file,
            line,
            column,
            message,
            help,
        }) => {
            let message = with_help(&message, help.as_deref());
            if file == under_test.file {
                let offset = line_col_to_offset(text, &starts, line, column);
                return vec![at(
                    offset,
                    token_len(text, offset),
                    DiagnosticSeverity::ERROR,
                    code::PROGRAM,
                    message,
                )];
            }
            return vec![at(
                0,
                0,
                DiagnosticSeverity::WARNING,
                code::PROGRAM,
                format!("{file}:{line}:{column}: {message}"),
            )];
        }
        Err(e) => {
            return vec![at(
                0,
                0,
                DiagnosticSeverity::ERROR,
                code::PROGRAM,
                e.to_string(),
            )];
        }
    };

    let Some(stanc) = stanc else {
        return Vec::new();
    };
    let Some(raw) = crate::stanc::run_stanc(stanc, &program.generated.source) else {
        return Vec::new(); // stanc accepts the program
    };
    let stanc_diags = parse_stanc_output(&raw);
    let mut out = Vec::new();
    let mut anywhere_in_tests = false;
    for d in &stanc_diags {
        let Some((_, file, source_line)) = program.locate(d.line) else {
            continue;
        };
        anywhere_in_tests = true;
        if file != under_test.file {
            continue;
        }
        let line_start = starts
            .get(source_line.saturating_sub(1))
            .copied()
            .unwrap_or(0);
        let line_end = text[line_start..]
            .find('\n')
            .map_or(text.len(), |n| line_start + n);
        let start = (line_start + d.column_start).min(line_end);
        let end = (line_start + d.column_end.max(d.column_start + 1)).min(line_end);
        // stanc names the generated `pkg__func`; the test says `pkg::func`.
        // `__` is reserved for generated names, so this cannot misfire.
        let mut message = d.message.clone();
        for name in
            std::iter::once(&under_test.package.name).chain(dependencies.iter().map(|p| &p.name))
        {
            message = message.replace(&format!("{name}__"), &format!("{name}::"));
        }
        out.push(Diagnostic {
            source: Some("stanc".to_string()),
            ..make(
                text,
                &starts,
                start..end,
                match d.severity {
                    StancSeverity::Error => DiagnosticSeverity::ERROR,
                    StancSeverity::Warning => DiagnosticSeverity::WARNING,
                },
                code::PROGRAM,
                message,
            )
        });
    }
    // An error outside every test body is in the package itself (the
    // library file shows it); say once that the tests cannot compile.
    if !anywhere_in_tests {
        if let Some(first) = stanc_diags
            .iter()
            .find(|d| d.severity == StancSeverity::Error)
        {
            out.push(at(
                0,
                0,
                DiagnosticSeverity::WARNING,
                code::PACKAGE,
                format!(
                    "the test program does not compile because of the package `{}` itself \
                     (stanc: {})",
                    under_test.manifest.name, first.message
                ),
            ));
        }
    }
    out
}

fn sources_with_buffer(
    under_test: &UnderTest,
    text: &str,
    parsed: laplacetest::TestFile,
) -> Vec<TestSource> {
    let mut sources: Vec<TestSource> = std::fs::read_dir(under_test.dir.join(TESTS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_test_path(p))
        .filter_map(|p| {
            let file = format!("{TESTS_DIR}/{}", p.file_name()?.to_string_lossy());
            if file == under_test.file {
                return None;
            }
            let text = std::fs::read_to_string(&p).ok()?;
            let parsed = laplacetest::parse(&text).ok()?;
            Some(TestSource { file, text, parsed })
        })
        .collect();
    sources.push(TestSource {
        file: under_test.file.clone(),
        text: text.to_string(),
        parsed,
    });
    // `laplace test` reads them in file-name order (`testing::discover`).
    sources.sort_by(|a, b| a.file.cmp(&b.file));
    sources
}

/// The dependencies the tests need, from the package's own `laplace.lock`,
/// loaded as `testing::prepare` loads them.
fn load_dependencies(
    under_test: &UnderTest,
    sources: &[TestSource],
    cache_root: &Path,
) -> Result<Vec<InstalledPackage>, String> {
    let needed = testing::needed_dependencies(&under_test.package, sources);
    if needed.is_empty() {
        return Ok(Vec::new());
    }
    let name = &under_test.manifest.name;
    let lock_path = under_test.dir.join("laplace.lock");
    let lock = read_lockfile(&lock_path).map_err(|e| {
        format!(
            "testing `{name}` needs {}, but the package's laplace.lock cannot be read: {e}\n  \
             help: run `laplace add <dependency>` in the package directory",
            needed.join(", ")
        )
    })?;
    for dep in &needed {
        if lock.get(dep).is_none() {
            return Err(format!(
                "testing `{name}` needs `{dep}`, which is not pinned in the package's \
                 laplace.lock\n  help: run `laplace add {dep}` (or `laplace install`) in the \
                 package directory"
            ));
        }
    }
    let mut out = Vec::new();
    for locked in lock.closure(&needed) {
        out.push(load_locked(&lock_path, cache_root, locked)?);
    }
    Ok(out)
}

fn load_locked(
    lock_path: &Path,
    cache_root: &Path,
    locked: &LockedPackage,
) -> Result<InstalledPackage, String> {
    let (dir, _note) = laplace::resolve::installed_package_dir(lock_path, cache_root, locked)
        .map_err(|e| e.to_string())?;
    if !dir.is_dir() {
        return Err(format!(
            "`{}@{}` is in the package's laplace.lock but not installed\n  help: run `laplace \
             install` in the package directory",
            locked.name, locked.version
        ));
    }
    laplace::package::load(&dir, &locked.name).map_err(|e| e.to_string())
}

// -- completion, hover, definition ------------------------------------------

/// Completions that are not `pkg::`: the assertions, and a `pkg::` starter
/// for the package under test and for every import of this file.
pub fn general_completions(path: &Path, text: &str) -> Vec<CompletionItem> {
    let mut items: Vec<CompletionItem> = ASSERTIONS
        .iter()
        .map(|(name, signature, doc)| CompletionItem {
            label: name.to_string(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some(signature.to_string()),
            documentation: Some(Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: doc.to_string(),
            })),
            ..Default::default()
        })
        .collect();
    let mut packages: Vec<String> = Vec::new();
    if let Ok(Some(u)) = load_under_test(path) {
        packages.push(u.manifest.name);
    }
    if let Ok(parsed) = laplacetest::parse(text) {
        packages.extend(parsed.imports.into_iter().map(|i| i.name));
    }
    packages.dedup();
    for name in packages {
        items.push(CompletionItem {
            label: format!("{name}::"),
            insert_text: Some(format!("{name}::")),
            kind: Some(CompletionItemKind::MODULE),
            detail: Some("library".to_string()),
            ..Default::default()
        });
    }
    items
}

/// `<package>::` completions when `package` is the package under test:
/// its public functions (a test may call only those).
pub fn own_package_completions(path: &Path, package: &str) -> Option<Vec<CompletionItem>> {
    let u = load_under_test(path).ok()??;
    if u.manifest.name != package {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    Some(
        u.package
            .signatures
            .iter()
            .filter(|s| u.package.exported.contains(&s.name))
            .map(|sig| CompletionItem {
                label: sig.name.clone(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some(signature_detail(sig)),
                documentation: sig
                    .doc
                    .as_ref()
                    .and_then(|d| d.brief.clone())
                    .map(Documentation::String),
                // One item per name: overloads are listed in the hover.
                ..Default::default()
            })
            .filter(|item| seen.insert(item.label.clone()))
            .collect(),
    )
}

fn signature_detail(sig: &FunctionSig) -> String {
    let params = sig
        .params
        .iter()
        .map(|(name, ty)| format!("{ty} {name}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{} {}({params})", sig.return_type, sig.name)
}

/// The Markdown hover for an assertion name at `offset`, if there is one.
pub fn assertion_hover(text: &str, offset: usize) -> Option<String> {
    let (start, end) = word_at(text, offset)?;
    let word = &text[start..end];
    let (_, signature, doc) = ASSERTIONS.iter().find(|(name, _, _)| *name == word)?;
    if !text[end..].trim_start().starts_with('(') {
        return None;
    }
    Some(format!("```stan\n{signature}\n```\n\n{doc}"))
}

/// Signature help for an assertion, with argument `arg` active.
pub fn assertion_signature(name: &str, arg: usize) -> Option<crate::sampler::features::Signature> {
    let (_, signature, doc) = ASSERTIONS.iter().find(|(n, _, _)| *n == name)?;
    let parameters: Vec<_> = crate::inlay::parameter_ranges(signature)
        .into_iter()
        .map(|r| (r, None))
        .collect();
    Some(crate::sampler::features::Signature {
        label: signature.to_string(),
        documentation: Some(doc.to_string()),
        active: (arg < parameters.len()).then_some(arg),
        parameters,
    })
}

/// The overloads of `<package>::<func>` when `package` is the package
/// under test, private ones included.
pub fn own_package_signatures(path: &Path, package: &str, func: &str) -> Option<Vec<FunctionSig>> {
    let u = load_under_test(path).ok()??;
    (u.manifest.name == package).then(|| {
        let sigs = u.package.signatures.iter();
        sigs.filter(|s| s.name == func).cloned().collect()
    })
}

/// The rendered docs of `<package>::<func>` when `package` is the package
/// under test, with a warning when the function is not `pub`.
pub fn own_package_hover(path: &Path, package: &str, func: &str) -> Option<String> {
    let u = load_under_test(path).ok()??;
    if u.manifest.name != package {
        return None;
    }
    let sigs: Vec<FunctionSig> = u
        .package
        .signatures
        .iter()
        .filter(|s| s.name == func)
        .cloned()
        .collect();
    if sigs.is_empty() {
        return None;
    }
    let mut rendered = laplace::docs::render_overloads(package, &sigs);
    if !u.package.exported.iter().any(|e| e == func) {
        rendered.push_str(
            "\n\nprivate: a test can call only the package's `pub` functions, as a user can",
        );
    }
    Some(rendered)
}

/// The package directory to look `<package>::<func>` up in, when `package`
/// is the package under test.
pub fn own_package_dir(path: &Path, package: &str) -> Option<PathBuf> {
    let (dir, _) = package_of(path)?;
    let manifest = laplace::manifest::read_package_manifest(&dir.join("laplace.toml")).ok()?;
    (manifest.name == package).then_some(dir)
}

// -- helpers ------------------------------------------------------------------

fn make(
    text: &str,
    starts: &[usize],
    range: std::ops::Range<usize>,
    severity: DiagnosticSeverity,
    code: &str,
    message: String,
) -> Diagnostic {
    let start = range.start.min(text.len());
    let end = range.end.clamp(start, text.len());
    Diagnostic {
        range: LspRange {
            start: offset_to_position(text, starts, start),
            end: offset_to_position(text, starts, end),
        },
        severity: Some(severity),
        code: Some(NumberOrString::String(code.to_string())),
        source: Some(SOURCE.to_string()),
        message,
        ..Default::default()
    }
}

fn with_help(message: &str, help: Option<&str>) -> String {
    match help {
        Some(help) => format!("{message}\n  help: {help}"),
        None => message.to_string(),
    }
}

/// 1-based line and column (as the compiler reports them) to a byte offset.
fn line_col_to_offset(text: &str, starts: &[usize], line: usize, column: usize) -> usize {
    let line_start = starts
        .get(line.saturating_sub(1))
        .copied()
        .unwrap_or(text.len());
    (line_start + column.saturating_sub(1)).min(text.len())
}

/// The length of the identifier, string or single character at `offset`.
fn token_len(text: &str, offset: usize) -> usize {
    let rest = &text[offset.min(text.len())..];
    if let Some(string) = rest.strip_prefix('"') {
        return string.find('"').map_or(1, |n| n + 2);
    }
    let ident = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'@')
        .count();
    if ident > 0 {
        ident
    } else {
        rest.chars().next().map_or(0, char::len_utf8)
    }
}

fn word_at(text: &str, offset: usize) -> Option<(usize, usize)> {
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    let offset = offset.min(bytes.len());
    let mut start = offset;
    while start > 0 && is_word(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = offset;
    while end < bytes.len() && is_word(bytes[end]) {
        end += 1;
    }
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const LIB: &str = "\
/** @laplace
 * @brief Log density of the half-normal distribution.
 */
pub real hn_lpdf(real x, real sigma) {
  return log(2) + normal_lpdf(x | 0, sigma);
}

real helper(real x) {
  return x;
}
";

    const GOOD: &str = "\
test \"matches the closed form\" {
  expect_near(hn::hn_lpdf(1.5 | 2.0), -1.2001885332046727, 1e-12);
}
";

    /// `<tmp>/hn/` with laplace.toml, hn.laplacelib and tests/.
    fn package(tmp: &Path) -> PathBuf {
        let dir = tmp.join("hn");
        fs::create_dir_all(dir.join("tests")).unwrap();
        fs::write(
            dir.join("laplace.toml"),
            "name = \"hn\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("hn.laplacelib"), LIB).unwrap();
        dir
    }

    fn check(path: &Path, text: &str, stanc: Option<&Path>) -> Vec<Diagnostic> {
        let cache = tempfile::tempdir().unwrap();
        diagnostics(path, text, cache.path(), stanc)
    }

    fn codes(diags: &[Diagnostic]) -> Vec<String> {
        diags
            .iter()
            .map(|d| match &d.code {
                Some(NumberOrString::String(s)) => s.clone(),
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_good_test_file_is_clean() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        assert!(check(&path, GOOD, None).is_empty());
    }

    #[test]
    fn the_buffer_is_checked_not_the_file_on_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        fs::write(&path, "this does not parse").unwrap();
        assert!(check(&path, GOOD, None).is_empty());
    }

    #[test]
    fn a_syntax_error_is_reported_where_the_compiler_puts_it() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        let text = "test \"a\" {\n}\nreal x = 1;\n";
        let diags = check(&path, text, None);
        assert_eq!(codes(&diags), [code::SYNTAX], "{diags:?}");
        assert_eq!(diags[0].range.start.line, 2);
        assert!(diags[0].message.contains("help:"), "{}", diags[0].message);
    }

    #[test]
    fn an_attribute_is_reserved() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        let diags = check(&path, &format!("@portable\n{GOOD}"), None);
        assert_eq!(codes(&diags), [code::SYNTAX], "{diags:?}");
        assert_eq!(diags[0].range.start.line, 0);
    }

    #[test]
    fn a_private_function_is_refused_at_its_call() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        let text = "test \"private\" {\n  expect_near(hn::helper(1.0), 1.0, 0);\n}\n";
        let diags = check(&path, text, None);
        assert_eq!(codes(&diags), [code::PROGRAM], "{diags:?}");
        assert_eq!(diags[0].range.start.line, 1);
        assert!(diags[0].message.contains("helper"), "{}", diags[0].message);
    }

    #[test]
    fn a_duplicate_test_name_across_files_is_found() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = package(tmp.path());
        fs::write(dir.join("tests/a.laplacetest"), GOOD).unwrap();
        let path = dir.join("tests/b.laplacetest");
        let diags = check(&path, GOOD, None);
        assert_eq!(codes(&diags), [code::PROGRAM], "{diags:?}");
        assert!(
            diags[0].message.contains("a second test named"),
            "{}",
            diags[0].message
        );
        assert!(
            diags[0].message.contains("tests/a.laplacetest:1"),
            "{}",
            diags[0].message
        );
    }

    #[test]
    fn an_undeclared_import_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        let diags = check(
            &path,
            &format!("library {{\n  import dist\n}}\n\n{GOOD}"),
            None,
        );
        assert_eq!(codes(&diags), [code::PROGRAM], "{diags:?}");
        assert!(diags[0].message.contains("`dist`"), "{}", diags[0].message);
    }

    #[test]
    fn a_file_outside_a_packages_tests_directory_is_flagged() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("loose.laplacetest");
        let diags = check(&path, GOOD, None);
        assert_eq!(codes(&diags), [code::NOT_IN_PACKAGE], "{diags:?}");
        assert_eq!(diags[0].severity, Some(DiagnosticSeverity::WARNING));
    }

    #[test]
    fn a_stanc_error_lands_on_its_line_in_the_test_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        let cache = tempfile::tempdir().unwrap();
        // Find the program line of the second body line by building the
        // program, then let a fake stanc report an error there.
        let text = "test \"t\" {\n  real y = 1;\n  expect_near(y, 1, 0);\n}\n";
        let u = load_under_test(&path).unwrap().unwrap();
        let parsed = laplacetest::parse(text).unwrap();
        let sources = sources_with_buffer(&u, text, parsed);
        let (program, _) = testing::build_program(ProgramInputs {
            package: &u.package,
            declared_dependencies: &[],
            dependencies: &[],
            sources: &sources,
            filter: None,
        })
        .unwrap();
        let program_line = (1..=program.generated.source.lines().count())
            .find(|&l| program.locate(l).is_some_and(|(_, _, src)| src == 2))
            .unwrap();
        let script = tmp.path().join("stanc.sh");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\ncat >/dev/null\ncat <<'EOF' 1>&2\nSemantic error in 'model.stan', line \
                 {program_line}, column 7 to column 8:\n   -------------------------------------------------\n\nIdentifier 'y' is bad.\nEOF\nexit 1\n"
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
        fs::set_permissions(&script, perms).unwrap();

        let diags = diagnostics(&path, text, cache.path(), Some(&script));
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].source.as_deref(), Some("stanc"));
        assert_eq!(
            diags[0].range.start,
            tower_lsp::lsp_types::Position::new(1, 7)
        );
        assert!(
            diags[0].message.contains("Identifier 'y' is bad"),
            "{}",
            diags[0].message
        );
    }

    /// The demo mistake from the 0.4 guide: `_lpdf` called without `|`.
    #[test]
    fn a_real_stanc_finds_a_missing_bar() {
        let Some(stanc) = crate::stanc::stanc_path() else {
            eprintln!("note: no `stanc` found -- skipping a real-stanc check");
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let path = package(tmp.path()).join("tests/basic.laplacetest");
        assert!(check(&path, GOOD, Some(stanc)).is_empty());
        let bad = GOOD.replace("1.5 | 2.0", "1.5, 2.0");
        let diags = check(&path, &bad, Some(stanc));
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].source.as_deref(), Some("stanc"));
        assert_eq!(diags[0].range.start.line, 1);
        assert!(!diags[0].message.contains("hn__"), "{}", diags[0].message);
    }

    #[test]
    fn completion_hover_and_definition_know_the_package_under_test() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = package(tmp.path());
        let path = dir.join("tests/basic.laplacetest");

        let own = own_package_completions(&path, "hn").unwrap();
        let labels: Vec<_> = own.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["hn_lpdf"], "only public functions");
        assert_eq!(
            own[0].detail.as_deref(),
            Some("real hn_lpdf(real x, real sigma)")
        );
        assert!(own_package_completions(&path, "other").is_none());

        let general: Vec<_> = general_completions(&path, GOOD)
            .into_iter()
            .map(|i| i.label)
            .collect();
        for want in [
            "expect_true",
            "expect_eq",
            "expect_near",
            "expect_rel_near",
            "hn::",
        ] {
            assert!(
                general.iter().any(|l| l == want),
                "missing {want}: {general:?}"
            );
        }

        let hover = own_package_hover(&path, "hn", "hn_lpdf").unwrap();
        assert!(hover.contains("half-normal"), "{hover}");
        let private = own_package_hover(&path, "hn", "helper").unwrap();
        assert!(private.contains("private"), "{private}");

        let at = GOOD.find("expect_near").unwrap() + 3;
        let md = assertion_hover(GOOD, at).unwrap();
        assert!(md.contains("expect_near(a, b, real tol)"), "{md}");
        assert!(assertion_hover(GOOD, GOOD.find("1e-12").unwrap()).is_none());

        assert_eq!(own_package_dir(&path, "hn"), Some(dir));
        assert_eq!(own_package_dir(&path, "other"), None);
    }
}
