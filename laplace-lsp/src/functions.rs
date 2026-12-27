//! The functions a `.laplace`, `.laplacelib` or `.laplacetest` can call:
//! its own, those of the other files of the library it is in, and its
//! packages'. One lookup for inlay hints, signature help, hover and
//! go-to-definition, so they cannot disagree about a function.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use laplace::parser::signatures::FunctionSig;

use crate::inlay::{self, Callee};
use crate::sampler::features::Signature;
use crate::{analysis, testfile, workspace};

/// What `y ~ f(...)` calls, in the order tried.
const DENSITY_SUFFIXES: [&str; 3] = ["_lpdf", "_lpmf", "_log"];

pub struct Functions<'a> {
    path: Option<&'a Path>,
    own: Vec<FunctionSig>,
    lockfile: Option<PathBuf>,
    cache_root: PathBuf,
    packages: RefCell<HashMap<String, Vec<FunctionSig>>>,
}

impl<'a> Functions<'a> {
    pub fn of(path: Option<&'a Path>, text: &str) -> Self {
        let mut own = analysis::user_signatures(text);
        for file in path.map(library_siblings).unwrap_or_default() {
            if let Ok(source) = std::fs::read_to_string(&file) {
                own.extend(analysis::user_signatures(&source));
            }
        }
        Functions {
            path,
            own,
            lockfile: path
                .and_then(Path::parent)
                .and_then(workspace::find_lockfile),
            cache_root: workspace::default_cache_root(),
            packages: RefCell::default(),
        }
    }

    /// Every overload of `f` or `pkg::f`; empty when there is none, or its
    /// package cannot be read (diagnostics say why).
    pub fn named(&self, name: &str) -> Vec<FunctionSig> {
        let Some((package, func)) = name.split_once("::") else {
            return self
                .own
                .iter()
                .filter(|s| s.name == name)
                .cloned()
                .collect();
        };
        if let Some(found) = self.packages.borrow().get(name) {
            return found.clone();
        }
        let found = self
            .path
            .filter(|p| testfile::is_test_path(p))
            .and_then(|p| testfile::own_package_signatures(p, package, func))
            .or_else(|| {
                let lockfile = self.lockfile.as_ref()?;
                laplace::docs::lookup(lockfile, &self.cache_root, package, func).ok()
            })
            .unwrap_or_default();
        self.packages
            .borrow_mut()
            .insert(name.to_string(), found.clone());
        found
    }

    /// What a call resolves to. The second value says the first parameter
    /// is not in the parentheses: it is the variate left of a `~`.
    pub fn called(&self, callee: &Callee) -> (Vec<FunctionSig>, bool) {
        if !callee.tilde {
            return (self.named(callee.name), false);
        }
        let found = DENSITY_SUFFIXES
            .iter()
            .map(|suffix| self.named(&format!("{}{suffix}", callee.name)))
            .find(|sigs| !sigs.is_empty())
            .unwrap_or_default();
        (found, true)
    }
}

/// The other source files of the library `path` is a file of (its
/// functions call theirs by their plain names). Empty for a model.
fn library_siblings(path: &Path) -> Vec<PathBuf> {
    let extension = |p: &Path| p.extension().and_then(|e| e.to_str()).map(str::to_string);
    let library = laplace::parser::laplacelib::LAPLACELIB_EXTENSION;
    if extension(path).as_deref() != Some(library) {
        return vec![];
    }
    let Some(dir) = path.parent().filter(|d| d.join("laplace.toml").is_file()) else {
        return vec![];
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p != path && matches!(extension(p).as_deref(), Some(e) if e == library || e == "stan")
        })
        .collect();
    files.sort();
    files
}

/// A signature written as its definition is, `real f(real x, vector y)`,
/// and the byte range of each parameter in it.
fn label(sig: &FunctionSig) -> (String, Vec<Range<usize>>) {
    let returns = sig.return_type.trim();
    let returns = returns.strip_prefix("pub ").unwrap_or(returns).trim();
    let mut label = format!("{returns} {}(", sig.name);
    let mut ranges = vec![];
    for (i, (name, ty)) in sig.params.iter().enumerate() {
        if i > 0 {
            label += ", ";
        }
        let start = label.len();
        label += &format!("{ty} {name}");
        ranges.push(start..label.len());
    }
    label.push(')');
    (label, ranges)
}

/// `sig` for signature help, with argument `arg` of its parameters active.
fn signature(sig: &FunctionSig, arg: usize) -> Signature {
    let (label, ranges) = label(sig);
    let doc = sig.doc.as_ref();
    let parameters: Vec<(Range<usize>, Option<String>)> = ranges
        .into_iter()
        .zip(&sig.params)
        .map(|(range, (name, _))| {
            let text = doc.and_then(|d| d.params.iter().find(|(n, _)| n == name));
            (range, text.map(|(_, t)| t.clone()))
        })
        .collect();
    Signature {
        label,
        documentation: doc.and_then(|d| d.brief.clone()),
        active: (arg < parameters.len()).then_some(arg),
        parameters,
    }
}

/// Signature help for the call open at `offset`: every overload, which one
/// to show first, and the argument the cursor is in.
pub fn signature_help(
    path: Option<&Path>,
    text: &str,
    offset: usize,
) -> Option<(Vec<Signature>, usize, usize)> {
    if crate::sampler::cursor::in_comment(text, offset) {
        return None;
    }
    let masked = inlay::mask(text);
    let call = inlay::open_call(&masked, offset)?;
    let (found, variate) = Functions::of(path, text).called(&call.callee);
    let arg = call.arg + usize::from(variate);
    let signatures: Vec<Signature> = if found.is_empty() {
        path.filter(|p| testfile::is_test_path(p))
            .and_then(|_| testfile::assertion_signature(call.callee.name, arg))
            .into_iter()
            .collect()
    } else {
        found.iter().map(|s| signature(s, arg)).collect()
    };
    if signatures.is_empty() {
        return None;
    }
    let first = signatures
        .iter()
        .position(|s| s.parameters.len() > arg)
        .unwrap_or(0);
    Some((signatures, first, arg))
}

/// The name of a function of this file (or its library) at `offset`, where
/// it is called or defined: its range, and its overloads. `y ~ f` finds
/// `f_lpdf`.
fn own_at(path: Option<&Path>, text: &str, offset: usize) -> Option<(Range<usize>, String)> {
    let masked = inlay::mask(text);
    let (range, tilde) = inlay::called_name_at(&masked, offset)?;
    let name = &masked[range.clone()];
    let functions = Functions::of(path, text);
    let (found, _) = functions.called(&Callee { name, tilde });
    let name = found.first()?.name.clone();
    Some((range, name))
}

/// Hover for one of the file's own functions.
pub fn own_hover(path: Option<&Path>, text: &str, offset: usize) -> Option<(Range<usize>, String)> {
    let (range, name) = own_at(path, text, offset)?;
    let sigs = Functions::of(path, text).named(&name);
    // The terminal rendering names the package; a file's own function has
    // none.
    let rendered: String = laplace::docs::render_overloads("", &sigs)
        .lines()
        .map(|l| format!("{}\n", l.strip_prefix("::").unwrap_or(l)))
        .collect();
    Some((range, crate::hover::markdown(&rendered)))
}

/// Where one of the file's own functions is defined: the file (`None` for
/// the document itself), its text, and the name's range in it.
pub fn own_definition(
    path: Option<&Path>,
    text: &str,
    offset: usize,
) -> Option<(Option<PathBuf>, String, Range<usize>)> {
    let (_, name) = own_at(path, text, offset)?;
    if let Some(range) = inlay::definition_of(&inlay::mask(text), &name) {
        return Some((None, text.to_string(), range));
    }
    path.map(library_siblings)
        .unwrap_or_default()
        .into_iter()
        .find_map(|file| {
            let source = std::fs::read_to_string(&file).ok()?;
            let range = inlay::definition_of(&inlay::mask(&source), &name)?;
            Some((Some(file), source, range))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "functions {
  // @laplace
  // @brief Shifts a value.
  // @param base where it starts
  real shift(real base, array[] real amount) { return base + amount[1]; }
  real skew_lpdf(real y, real loc, real width) { return 0; }
}
model {
  target += shift(1, {2, 3});
  z ~ skew(0, 1);
}
";

    /// Signature help with the cursor at the end of `typed`, in a model
    /// body that is otherwise unfinished: label, active parameter's text.
    fn help(typed: &str) -> Option<(String, Option<String>)> {
        let text = MODEL.replace("  z ~ skew(0, 1);\n", &format!("  {typed}\n"));
        let offset = text.find(typed).unwrap() + typed.len();
        let (sigs, first, _) = signature_help(None, &text, offset)?;
        let s = &sigs[first];
        let active = s.active.map(|i| s.label[s.parameters[i].0.clone()].into());
        Some((s.label.clone(), active))
    }

    #[test]
    fn signature_help_while_a_call_is_being_typed() {
        let shift = "real shift(real base, array[] real amount)".to_string();
        assert_eq!(
            help("real a = shift("),
            Some((shift.clone(), Some("real base".into())))
        );
        // Commas in brackets, braces and nested calls are not this call's.
        for typed in [
            "real a = shift(x[1, 2], ",
            "real a = shift(fmax(1, 2), ",
            "real a = shift(1, {2, 3",
        ] {
            assert_eq!(
                help(typed),
                Some((shift.clone(), Some("array[] real amount".into()))),
                "{typed}"
            );
        }
        // The variate is left of the `~`, and first before the bar.
        let skew = "real skew_lpdf(real y, real loc, real width)".to_string();
        assert_eq!(
            help("z ~ skew("),
            Some((skew.clone(), Some("real loc".into())))
        );
        assert_eq!(
            help("target += skew_lpdf(z | 0, "),
            Some((skew.clone(), Some("real width".into())))
        );
        // Too many arguments: the signature, with nothing active.
        assert_eq!(help("z ~ skew(1, 2, 3"), Some((skew, None)));
        // Not a call of ours, not in a call, in a comment.
        for typed in ["real a = exp(", "real a = shift(1, {2}", "// shift("] {
            let closed = typed.ends_with('}');
            assert_eq!(help(typed).is_some(), closed, "{typed}");
        }
        assert_eq!(help("real a = shift(1, b);"), None);
    }

    #[test]
    fn signature_help_carries_the_docs() {
        let offset = MODEL.find("shift(1").unwrap() + "shift(".len();
        let (sigs, _, arg) = signature_help(None, MODEL, offset).unwrap();
        assert_eq!(arg, 0);
        assert_eq!(sigs[0].documentation.as_deref(), Some("Shifts a value."));
        assert_eq!(sigs[0].parameters[0].1.as_deref(), Some("where it starts"));
    }

    #[test]
    fn hover_and_definition_of_the_files_own_functions() {
        let at = |s: &str| MODEL.find(s).unwrap() + 1;
        let (range, md) = own_hover(None, MODEL, at("shift(1")).unwrap();
        assert_eq!(&MODEL[range], "shift");
        assert!(md.contains("\nshift(base: real"), "{md}");
        assert!(md.contains("Shifts a value."), "{md}");
        for (call, name) in [("shift(1", "shift"), ("skew(0", "skew_lpdf")] {
            let (file, _, range) = own_definition(None, MODEL, at(call)).unwrap();
            assert_eq!(file, None);
            assert_eq!(&MODEL[range.clone()], name);
            assert!(MODEL[..range.start].ends_with("real "));
        }
        assert!(own_hover(None, MODEL, at("target")).is_none());
        assert!(own_hover(None, MODEL, at("base +")).is_none());
    }

    #[test]
    fn a_librarys_other_files_are_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(tmp.path().join(name), text).unwrap();
        write("laplace.toml", "name = \"p\"\nversion = \"0.1.0\"\n");
        write(
            "a.laplacelib",
            "pub real inner(real low, real high) {\n  return low;\n}\n",
        );
        let text = "pub real outer(real q) {\n  return inner(q, 2);\n}\n";
        write("b.laplacelib", text);
        let path = tmp.path().join("b.laplacelib");
        let at = text.find("inner").unwrap();
        let (sigs, ..) = signature_help(Some(&path), text, at + 6).unwrap();
        assert_eq!(sigs[0].label, "real inner(real low, real high)");
        let (file, source, range) = own_definition(Some(&path), text, at).unwrap();
        assert_eq!(file, Some(tmp.path().join("a.laplacelib")));
        assert_eq!(&source[range], "inner");
    }
}
