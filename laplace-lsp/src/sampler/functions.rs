//! The functions a Lapis file or a `.lapsampler` target can name, with
//! where each is defined: one lookup for inlay hints, signature help,
//! hover, completion and go-to-definition.
//!
//! The document's own functions are read from its text as it is, not from
//! a parse of it: while a call is being typed the file does not parse, and
//! that is when its signature is needed. Other files come from the editor
//! API (`shared_functions`, `library_functions`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use laplace::parser::signatures::{
    as_line_comments, comment_start, doc_from_lines, extract_signatures, Doc,
};
use laplace_sampler_syntax::editor::{
    library_functions, shared_functions, Project, SharedFunction,
};

use super::{cursor, project_for, Language};
use crate::inlay;

/// A function, for showing and finding.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    /// `real shift(real base, real amount)`.
    pub signature: String,
    /// Markdown.
    pub doc: Option<String>,
    /// `None`: the document itself.
    pub file: Option<PathBuf>,
    /// Marked `pub`: what a package's importers can call.
    pub public: bool,
}

pub struct Functions<'a> {
    language: Language,
    path: &'a Path,
    text: &'a str,
    project: Project,
    /// Each source (`""` for this file and its package, `pkg`, `./file`),
    /// read once.
    sources: RefCell<HashMap<String, Vec<Function>>>,
}

impl<'a> Functions<'a> {
    pub fn new(language: Language, path: &'a Path, text: &'a str) -> Self {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        Self::in_project(language, path, text, project_for(dir))
    }

    pub fn in_project(language: Language, path: &'a Path, text: &'a str, project: Project) -> Self {
        Functions {
            language,
            path,
            text,
            project,
            sources: RefCell::default(),
        }
    }

    /// Every function of a source: `""` (a Lapis file's own and its
    /// package's), an imported package, or a path (a sampler's only).
    pub fn of(&self, source: &str) -> Vec<Function> {
        if let Some(found) = self.sources.borrow().get(source) {
            return found.clone();
        }
        let found = match (self.language, source) {
            (Language::Kernel, "") => {
                let mut all = own_functions(self.text);
                // Of the directory's other files only: this one's text is
                // left empty, so that it always parses.
                all.extend(from_files(shared_functions(
                    &self.path.display().to_string(),
                    "",
                )));
                all
            }
            (Language::Sampler, "") => vec![],
            (Language::Sampler, s) if is_path(s) => {
                let dir = self.path.parent().unwrap_or_else(|| Path::new("."));
                let file = dir.join(s);
                std::fs::read_to_string(&file)
                    .map(|t| from_files(shared_functions(&file.display().to_string(), &t)))
                    .unwrap_or_default()
            }
            (_, package) => from_files(library_functions(&self.project, package)),
        };
        self.sources
            .borrow_mut()
            .insert(source.to_string(), found.clone());
        found
    }

    /// The overloads of a callee as written: `f`, `pkg::f`,
    /// `./model.lapis::f`.
    pub fn named(&self, callee: &str) -> Vec<Function> {
        let (source, name) = callee.rsplit_once("::").unwrap_or(("", callee));
        let mut found = self.of(source.trim());
        found.retain(|f| f.name == name);
        found
    }

    /// The function named at `offset`, called or defined there: the range
    /// of its name (with its source), and its overloads.
    pub fn at(&self, offset: usize) -> Option<(Range<usize>, Vec<Function>)> {
        let masked = inlay::mask(self.text);
        let range = inlay::callee_range_at(&masked, offset)?;
        let found = self.named(&masked[range.clone()]);
        (!found.is_empty()).then_some((range, found))
    }
}

fn is_path(source: &str) -> bool {
    source.starts_with("./") || source.starts_with("../") || source.starts_with('/')
}

/// The functions of every `functions { }` block in a Lapis text, inside
/// its kernel or not.
fn own_functions(text: &str) -> Vec<Function> {
    let masked = inlay::mask(text);
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = masked[from..].find("functions").map(|i| from + i) {
        from = i + "functions".len();
        let word = !masked[..i].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let rest = &masked[from..];
        let Some(body) = rest.trim_start().strip_prefix('{').filter(|_| word) else {
            continue;
        };
        let start = masked.len() - body.len();
        let end = block_end(&masked, start);
        for sig in extract_signatures(&text[start..end]) {
            let returns = sig.return_type.trim();
            let public = returns.starts_with("pub ");
            let returns = returns.trim_start_matches("pub ").trim();
            let params: Vec<String> = sig.params.iter().map(|(n, t)| format!("{t} {n}")).collect();
            out.push(Function {
                signature: format!("{returns} {}({})", sig.name, params.join(", ")),
                doc: doc_above(text, start + sig.header_offset),
                name: sig.name,
                file: None,
                public,
            });
        }
        from = end;
    }
    out
}

/// The `}` closing the block whose body starts at `start`, or the end.
fn block_end(masked: &str, start: usize) -> usize {
    let mut depth = 0;
    for (i, c) in masked[start..].bytes().enumerate() {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 0 => return start + i,
            b'}' => depth -= 1,
            _ => {}
        }
    }
    masked.len()
}

/// The comment right above the line of byte `at` (`//` lines or a
/// `/** */` block), read as `laplace doc` reads a Lapis function's: with
/// tags, as a `.laplacelib` doc; without, the comment itself is the
/// description.
fn doc_above(text: &str, at: usize) -> Option<String> {
    let above: Vec<&str> = text[..text[..at].rfind('\n')?].lines().collect();
    let from = comment_start(&above, above.len());
    let mut lines: Vec<String> = as_line_comments(&above[from..])
        .iter()
        .map(|l| l.trim().trim_start_matches('/').trim().to_string())
        .collect();
    if let Some(marker) = lines.iter().rposition(|l| l == "@laplace") {
        lines.drain(..=marker);
    } else if !lines.iter().any(|l| l.starts_with('@')) {
        let description = lines.join("\n").trim().to_string();
        return (!description.is_empty()).then_some(description);
    }
    let comments: Vec<String> = lines.iter().map(|l| format!("// {l}")).collect();
    doc_markdown(&doc_from_lines(&comments))
}

fn doc_markdown(doc: &Doc) -> Option<String> {
    let mut parts: Vec<String> = doc.brief.iter().cloned().collect();
    let params: Vec<String> = doc
        .params
        .iter()
        .map(|(name, text)| format!("- `{name}`: {text}"))
        .collect();
    if !params.is_empty() {
        parts.push(params.join("\n"));
    }
    parts.extend(doc.return_doc.iter().map(|r| format!("Returns {r}")));
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// The editor API's functions, with what it leaves out (`pub`, and doc
/// blocks) read from their files.
fn from_files(found: Vec<SharedFunction>) -> Vec<Function> {
    let mut own: HashMap<String, Vec<Function>> = HashMap::new();
    found
        .into_iter()
        .map(|f| {
            let file = own.entry(f.file.clone()).or_insert_with(|| {
                std::fs::read_to_string(&f.file)
                    .map(|t| own_functions(&t))
                    .unwrap_or_default()
            });
            let written = file.iter().find(|w| w.name == f.name);
            Function {
                public: written.is_some_and(|w| w.public),
                doc: written.and_then(|w| w.doc.clone()).or(f.doc),
                name: f.name,
                signature: f.signature,
                file: Some(PathBuf::from(f.file)),
            }
        })
        .collect()
}

/// Hover for the function at `offset`.
pub fn hover(functions: &Functions, offset: usize) -> Option<(Range<usize>, String)> {
    let (range, found) = functions.at(offset)?;
    let signatures: Vec<&str> = found.iter().map(|f| f.signature.as_str()).collect();
    let mut md = format!("```lapis\n{}\n```", signatures.join("\n"));
    if let Some(doc) = found.iter().find_map(|f| f.doc.as_ref()) {
        md += &format!("\n\n{doc}");
    }
    if let Some(file) = found.iter().find_map(|f| f.file.as_ref()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        md += &format!("\n\nDefined in `{name}`.");
    }
    Some((range, md))
}

/// Where the function at `offset` is defined: the file (`None`: the
/// document), its text, and the name's range in it.
pub fn definition(
    functions: &Functions,
    offset: usize,
) -> Option<(Option<PathBuf>, String, Range<usize>)> {
    let (_, found) = functions.at(offset)?;
    let f = found.into_iter().next()?;
    let text = match &f.file {
        None => functions.text.to_string(),
        Some(file) => std::fs::read_to_string(file).ok()?,
    };
    let range = inlay::definition_of(&inlay::mask(&text), &f.name)?;
    Some((f.file, text, range))
}

/// The functions offered after `source::` in front of `offset`: an
/// imported package's public ones, or a local file's.
pub fn completions(functions: &Functions, offset: usize) -> Option<Vec<super::features::Item>> {
    let masked = cursor::mask_comments(functions.text);
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let start = masked[..offset].trim_end_matches(word).len();
    let before = masked[..start].strip_suffix("::")?;
    let source = before
        .rsplit(|c: char| c.is_whitespace() || "(),;={}".contains(c))
        .next()
        .map(|s| {
            // `a*pkg::f`: an operator may touch a package's name.
            if is_path(s) {
                s
            } else {
                s.rsplit(|c| !word(c)).next().unwrap_or(s)
            }
        })
        .filter(|s| !s.is_empty())?;
    let items = functions
        .of(source)
        .into_iter()
        .filter(|f| f.public || is_path(source))
        .map(|f| super::features::Item {
            label: f.name.clone(),
            kind: super::features::ItemKind::Function,
            detail: Some(f.signature),
            documentation: f.doc,
            insert: format!("{}($0)", f.name),
            replace: start..offset,
            sort: format!("0{}", f.name),
        })
        .collect();
    Some(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "functions {
  // Moves a value.
  pub real shift(real base, real amount) { return base + amount; }
}
kernel k {
  functions {
    vector halve(vector whole) { return whole / 2; }
  }
  step {
    real a = shift(1, 2);
    move(halve(q));
  }
}
";

    fn functions(text: &str) -> Functions<'_> {
        Functions::new(Language::Kernel, Path::new("/nowhere/k.lapis"), text)
    }

    #[test]
    fn a_files_own_functions_are_found_while_it_does_not_parse() {
        for text in [
            MODEL.to_string(),
            MODEL.replace("shift(1, 2);", "shift(1, "),
        ] {
            let f = functions(&text);
            let shift = &f.named("shift")[0];
            assert_eq!(shift.signature, "real shift(real base, real amount)");
            assert_eq!(shift.doc.as_deref(), Some("Moves a value."));
            assert!(shift.public);
            assert!(!f.named("halve")[0].public);
        }
    }

    #[test]
    fn a_tagged_comment_is_read_like_a_librarys() {
        for comment in [
            "  // A note.\n  // @laplace\n  // @brief Moves it.\n  // @param base the start\n",
            "  /**\n   * @laplace\n   * @brief Moves it.\n   * @param base the start\n   */\n",
        ] {
            let text = MODEL.replace("  // Moves a value.\n", comment);
            assert_eq!(
                functions(&text).named("shift")[0].doc.as_deref(),
                Some("Moves it.\n\n- `base`: the start"),
                "{comment}"
            );
        }
    }

    #[test]
    fn hover_and_definition() {
        let f = functions(MODEL);
        let at = MODEL.find("shift(1").unwrap();
        let (range, md) = hover(&f, at + 2).unwrap();
        assert_eq!(range, at..at + 5);
        assert_eq!(
            md,
            "```lapis\nreal shift(real base, real amount)\n```\n\nMoves a value."
        );
        let (file, _, range) = definition(&f, MODEL.find("halve(q").unwrap()).unwrap();
        assert_eq!(file, None);
        assert_eq!(range.start, MODEL.find("halve(vector").unwrap());
        assert!(hover(&f, MODEL.find("move").unwrap()).is_none());
    }

    #[test]
    fn a_packages_and_a_local_files_functions() {
        use laplace::resolve::lockfile::{write_lockfile, LockedPackage, Lockfile};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("gp/models")).unwrap();
        std::fs::write(
            root.join("gp/laplace.toml"),
            "name = \"gp\"\nversion = \"0.1.0\"\nkind = \"models\"\nlaplace = \">=0.5\"\n",
        )
        .unwrap();
        let cov = "functions {\n  pub real cov(real reach) { return hidden(reach); }\n  \
                   real hidden(real h) { return h; }\n}\n";
        std::fs::write(root.join("gp/models/cov.lapis"), cov).unwrap();
        let app = root.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let lock = Lockfile {
            root: vec!["gp".into()],
            packages: vec![LockedPackage {
                kind: laplace::manifest::PackageKind::Models,
                ..LockedPackage::leaf("gp", "0.1.0", "sha256:0", "path+../gp")
            }],
        };
        write_lockfile(&app.join("laplace.lock"), &lock).unwrap();
        let text =
            "library { import gp }\nfunctions {\n  real f(real x) { return 2 * gp::cov(x); }\n}\n";
        let path = app.join("m.lapis");
        let project = || Project {
            dir: app.clone(),
            cache_root: root.join("cache"),
        };
        let f = Functions::in_project(Language::Kernel, &path, text, project());
        let at = text.find("cov(").unwrap();
        assert_eq!(f.at(at).unwrap().1[0].signature, "real cov(real reach)");
        let (file, source, range) = definition(&f, at).unwrap();
        assert!(file.unwrap().ends_with("cov.lapis"));
        assert_eq!(&source[range], "cov");
        // Only what an importer may call is offered.
        let labels = |f: &Functions, offset| -> Vec<String> {
            let items = completions(f, offset).unwrap();
            items.into_iter().map(|i| i.label).collect()
        };
        assert_eq!(labels(&f, at + 1), ["cov"]);
        assert!(completions(&f, text.find("return").unwrap()).is_none());

        // A sampler's target names a local file's functions, `pub` or not.
        std::fs::write(&path, "functions {\n  real lik(real y) { return y; }\n}\n").unwrap();
        let sampler = "sampler s {\n  target {\n    log_density = ./m.lapis::lik(y);\n  }\n}\n";
        let s_path = app.join("s.lapsampler");
        let f = Functions::in_project(Language::Sampler, &s_path, sampler, project());
        assert_eq!(labels(&f, sampler.find("lik(").unwrap()), ["lik"]);
        let (file, ..) = definition(&f, sampler.find("lik(").unwrap()).unwrap();
        assert!(file.unwrap().ends_with("m.lapis"));
    }
}
