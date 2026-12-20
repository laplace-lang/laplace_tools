//! Parameter-name inlay hints, as rust-analyzer shows them: `mu:` before
//! the second argument of `normal_lpdf(y | mu, sigma)`.
//!
//! This module is the language-independent part, and pure: it finds the
//! calls in a (comment- and string-masked) text, asks a lookup for the
//! parameter names of each callee, and decides which arguments get a hint.
//! Each language supplies the lookup (`backend.rs`): the `.lapis`
//! built-ins and shared functions, a `.lapsampler` target's functions, a
//! `.laplace` file's own functions and its packages'. Stan's own built-ins
//! get none: the bundled list has no parameter names, and no hint is
//! better than a wrong one.
//!
//! A hint is left out, as rust-analyzer leaves it out:
//! - when the argument already says it: it is the parameter's name, or
//!   ends in `_name` / `.name`, or starts with `name_` (case-insensitive);
//!   and, beyond rust-analyzer, when the parameter is the argument's name
//!   with a part added (`move(q)` for `q_new`, `f(beta)` for `prior_beta`),
//!   which would otherwise repeat on every `move` of a kernel;
//! - for a parameter whose name is one letter (`x`, `y`) or starts with `_`;
//! - for a one-parameter function whose name ends with the parameter's
//!   (`log_mu(mu_hat)`);
//! - where overloads disagree: a position gets a hint only if every
//!   overload taking that many arguments names it the same.

use std::ops::Range;

use crate::sampler::functions::{Function, Functions};

/// One hint: `label` (the parameter's name and `:`) shown at byte `offset`
/// of the text, before an argument.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub offset: usize,
    pub label: String,
    /// The argument is a literal (a number, `true`/`false`, a string):
    /// the hints a `literals` setting keeps.
    pub literal: bool,
}

/// A called function, as the lookup sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Callee<'a> {
    /// As written: `f`, `pkg::f`, `./model.lapis::f`.
    pub name: &'a str,
    /// Written as a sampling statement, `y ~ name(...)`: the lookup should
    /// answer for `name_lpdf` / `name_lpmf`, whose first parameter (the
    /// variate, left of `~`) is not in the parentheses.
    pub tilde: bool,
}

/// The type words a function definition's header starts with, in Stan and
/// in lapis: a name after one of these is being defined, not called.
const TYPE_WORDS: &[&str] = &[
    "int",
    "real",
    "complex",
    "vector",
    "row_vector",
    "matrix",
    "complex_vector",
    "complex_row_vector",
    "complex_matrix",
    "void",
    "array",
    "data",
];

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Parameter names from a signature label: `real normal_lpdf(real|vector y
/// | real|vector mu, real|vector sigma)` -> `[y, mu, sigma]`. The pieces are
/// split at top-level commas and at a ` | ` with space on both sides (the
/// conditional bar; `real|vector` is a type). A piece's name is its last
/// identifier.
pub fn parameter_names(signature: &str) -> Vec<String> {
    parameter_ranges(signature)
        .into_iter()
        .filter_map(|r| {
            let piece = &signature[r];
            let end = piece.len() - piece.bytes().rev().take_while(|c| !is_ident(*c)).count();
            let start = piece[..end]
                .bytes()
                .rposition(|c| !is_ident(c))
                .map_or(0, |i| i + 1);
            let name = &piece[start..end];
            (!name.is_empty()).then(|| name.to_string())
        })
        .collect()
}

/// The (trimmed) range of each parameter in a signature label, split as
/// [`parameter_names`] says. `...` is not a parameter.
pub fn parameter_ranges(signature: &str) -> Vec<Range<usize>> {
    // The parameter list's `(`: the first one not opening a `tuple(...)`
    // return type.
    let Some(open) = signature
        .match_indices('(')
        .map(|(i, _)| i)
        .find(|&i| word_before(signature, i).map(|(_, w)| w) != Some("tuple"))
    else {
        return vec![];
    };
    let b = signature.as_bytes();
    let mut depth = 0;
    let mut pieces = vec![];
    let mut start = open + 1;
    let mut close = signature.len();
    for i in open + 1..b.len() {
        match b[i] {
            b'(' | b'[' => depth += 1,
            b')' if depth == 0 => {
                close = i;
                break;
            }
            b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                pieces.push(start..i);
                start = i + 1;
            }
            b'|' if depth == 0 && i > 0 && b[i - 1] == b' ' && b.get(i + 1) == Some(&b' ') => {
                pieces.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(start..close);
    pieces
        .into_iter()
        .map(|r| {
            let t = &signature[r.clone()];
            let lead = t.len() - t.trim_start().len();
            r.start + lead..(r.start + t.trim_end().len()).max(r.start + lead)
        })
        .filter(|r| !r.is_empty() && &signature[r.clone()] != "...")
        .collect()
}

/// A call being written: its callee, and which argument the cursor is in
/// (0-based; `|` separates arguments as `,` does).
#[derive(Debug, PartialEq)]
pub struct OpenCall<'a> {
    pub callee: Callee<'a>,
    pub arg: usize,
}

/// The innermost call whose `(` is open at `offset` in `masked`, however
/// unfinished the text after it is.
pub fn open_call(masked: &str, offset: usize) -> Option<OpenCall<'_>> {
    let b = masked.as_bytes();
    let mut depth = 0;
    let mut arg = 0;
    for i in (0..offset.min(b.len())).rev() {
        match b[i] {
            b')' | b']' | b'}' => depth += 1,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'(' => match callee_at(masked, i) {
                Some((_, _, true)) => return None,
                Some((start, name, false)) if !KEYWORDS.contains(&name) => {
                    let tilde = matches!(char_before(masked, start), Some((_, b'~')));
                    let callee = Callee { name, tilde };
                    return Some(OpenCall { callee, arg });
                }
                // A plain parenthesis: part of an argument of what is
                // around it.
                _ => arg = 0,
            },
            // Inside an index, or an array literal (`{1, 2}`); any other
            // `{` opens a block.
            b'[' => arg = 0,
            b'{' => match char_before(masked, i) {
                Some((_, b'(' | b',' | b'{' | b'=' | b'|')) => arg = 0,
                _ => return None,
            },
            b';' => return None,
            b',' if depth == 0 => arg += 1,
            b'|' if depth == 0 && b.get(i + 1) != Some(&b'|') && (i == 0 || b[i - 1] != b'|') => {
                arg += 1
            }
            _ => {}
        }
    }
    None
}

/// Words that a `(` follows without making a call.
const KEYWORDS: &[&str] = &["if", "while", "for", "return", "else", "in"];

/// The callee at `offset`, qualified as written (`pkg::f`,
/// `./model.lapis::f`), where it is called or defined.
pub fn callee_range_at(masked: &str, offset: usize) -> Option<Range<usize>> {
    let b = masked.as_bytes();
    let mut end = offset.min(b.len());
    while end < b.len() && (is_ident(b[end]) || b"./:".contains(&b[end])) {
        end += 1;
    }
    let open = end + masked[end..].len() - masked[end..].trim_start().len();
    if b.get(open) != Some(&b'(') {
        return None;
    }
    let (start, _, _) = callee_at(masked, open)?;
    (start..=end).contains(&offset).then_some(start..end)
}

/// The unqualified function name at `offset`, where it is called or
/// defined: its range, and whether it is a sampling statement's.
pub fn called_name_at(masked: &str, offset: usize) -> Option<(Range<usize>, bool)> {
    let b = masked.as_bytes();
    let mut end = offset.min(b.len());
    while end < b.len() && is_ident(b[end]) {
        end += 1;
    }
    let open = end + masked[end..].len() - masked[end..].trim_start().len();
    if b.get(open) != Some(&b'(') {
        return None;
    }
    let (start, name, _) = callee_at(masked, open)?;
    if name.contains("::") || !(start..=end).contains(&offset) {
        return None;
    }
    Some((
        start..end,
        matches!(char_before(masked, start), Some((_, b'~'))),
    ))
}

/// The range of the name of the function `name` where `masked` first
/// defines it.
pub fn definition_of(masked: &str, name: &str) -> Option<Range<usize>> {
    masked
        .match_indices('(')
        .filter_map(|(open, _)| callee_at(masked, open))
        .find(|(_, n, definition)| *definition && *n == name)
        .map(|(start, n, _)| start..start + n.len())
}

/// A call found in the text: the callee and each argument's trimmed range.
#[derive(Debug, PartialEq)]
struct Call<'a> {
    callee: Callee<'a>,
    args: Vec<Range<usize>>,
}

/// The word before byte `end` (skipping whitespace back), and where it
/// starts.
fn word_before(masked: &str, end: usize) -> Option<(usize, &str)> {
    let b = masked.as_bytes();
    let mut e = end;
    while e > 0 && b[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    let mut s = e;
    while s > 0 && is_ident(b[s - 1]) {
        s -= 1;
    }
    (s < e).then(|| (s, &masked[s..e]))
}

/// The character before byte `end`, skipping whitespace.
fn char_before(masked: &str, end: usize) -> Option<(usize, u8)> {
    let b = masked.as_bytes();
    let mut e = end;
    while e > 0 && b[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    (e > 0).then(|| (e - 1, b[e - 1]))
}

/// The byte of the `(` matching the `)` at `close`.
fn matching_open(b: &[u8], close: usize) -> Option<usize> {
    let mut depth = 0;
    for i in (0..close).rev() {
        match b[i] {
            b')' => depth += 1,
            b'(' if depth == 0 => return Some(i),
            b'(' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The callee of the `(` at `open`: a name, maybe qualified (`pkg::f`) or
/// behind a path (`./model.lapis::f`), and whether the call is a
/// definition's header instead (`real f(`, `tuple(real, int) f(`).
fn callee_at(masked: &str, open: usize) -> Option<(usize, &str, bool)> {
    let b = masked.as_bytes();
    let (mut start, _) = word_before(masked, open)?;
    if !b[start].is_ascii_alphabetic() && b[start] != b'_' {
        return None;
    }
    // A qualified name: `a::b::f`, or a path before `::`.
    while start >= 2 && &masked[start - 2..start] == "::" {
        let mut s = start - 2;
        while s > 0 && !b[s - 1].is_ascii_whitespace() && !b"(),;=:{}".contains(&b[s - 1]) {
            s -= 1;
        }
        if s == start - 2 {
            break;
        }
        start = s;
    }
    let name = masked[start..open].trim_end();
    let definition = match char_before(masked, start) {
        Some((at, b')')) => {
            matching_open(b, at)
                .and_then(|o| word_before(masked, o))
                .map(|(_, w)| w)
                == Some("tuple")
        }
        Some((_, b']')) => true,
        Some((at, c)) if is_ident(c) => {
            word_before(masked, at + 1).is_some_and(|(_, w)| TYPE_WORDS.contains(&w))
        }
        _ => false,
    };
    Some((start, name, definition))
}

/// Every call in `masked` whose `(` lies in `within`.
fn calls(masked: &str, within: Range<usize>) -> Vec<Call<'_>> {
    let b = masked.as_bytes();
    let mut out = vec![];
    for open in within.start..within.end.min(b.len()) {
        if b[open] != b'(' {
            continue;
        }
        let Some((start, name, definition)) = callee_at(masked, open) else {
            continue;
        };
        if definition {
            continue;
        }
        let tilde = matches!(char_before(masked, start), Some((_, b'~')));
        // The arguments: split at top-level `,` and at a single `|`.
        let mut args = vec![];
        let mut depth = 0;
        let mut arg_start = open + 1;
        let mut closed = false;
        let mut i = open + 1;
        while i < b.len() {
            match b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' if depth == 0 => {
                    args.push(arg_start..i);
                    closed = true;
                    break;
                }
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    args.push(arg_start..i);
                    arg_start = i + 1;
                }
                b'|' if depth == 0 => {
                    if b.get(i + 1) == Some(&b'|') {
                        i += 1;
                    } else {
                        args.push(arg_start..i);
                        arg_start = i + 1;
                    }
                }
                b';' if depth == 0 => break,
                _ => {}
            }
            i += 1;
        }
        if !closed {
            continue;
        }
        let args: Vec<Range<usize>> = args
            .into_iter()
            .map(|r| {
                let t = &masked[r.clone()];
                let lead = t.len() - t.trim_start().len();
                r.start + lead..r.start + t.trim_end().len()
            })
            .collect();
        // `f()`: no arguments.
        if args.len() == 1 && args[0].is_empty() {
            continue;
        }
        out.push(Call {
            callee: Callee { name, tilde },
            args,
        });
    }
    out
}

/// The identifier an argument is, if it is one (`mu`, `theta.1`'s
/// `theta`... only a plain or dotted name, lower-cased).
fn argument_name(arg: &str) -> Option<String> {
    let last = arg.rsplit('.').next()?;
    (!last.is_empty() && last.bytes().all(is_ident) && !last.as_bytes()[0].is_ascii_digit())
        .then(|| last.to_ascii_lowercase())
}

fn is_literal(arg: &str) -> bool {
    let a = arg.strip_prefix('-').unwrap_or(arg).trim_start();
    a.starts_with('"')
        || a == "true"
        || a == "false"
        || a.as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
            && a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".+-_".contains(&c))
}

/// Whether the argument already names the parameter.
fn says_it(arg: &str, param: &str) -> bool {
    let param = param.to_ascii_lowercase();
    let Some(a) = argument_name(arg) else {
        return false;
    };
    let a = a.trim_start_matches('_');
    a == param
        || a.ends_with(&format!("_{param}"))
        || a.starts_with(&format!("{param}_"))
        // Beyond rust-analyzer: the other way round too, `q` for `q_new`.
        || param.starts_with(&format!("{a}_"))
        || param.ends_with(&format!("_{a}"))
}

/// The hints for the calls in `masked` whose `(` lies in `within`.
/// `lookup` gives the parameter names of each overload of a callee (`None`
/// or empty: no hints for it).
pub fn hints(
    masked: &str,
    within: Range<usize>,
    lookup: &dyn Fn(&Callee) -> Option<Vec<Vec<String>>>,
) -> Vec<Hint> {
    let mut out = vec![];
    for call in calls(masked, within) {
        let Some(overloads) = lookup(&call.callee) else {
            continue;
        };
        let n = call.args.len();
        let mut fitting: Vec<&Vec<String>> = overloads.iter().filter(|o| o.len() == n).collect();
        // A call still missing arguments: the names of those written so
        // far, so that hints do not vanish until the last one is typed.
        if fitting.is_empty() {
            fitting = overloads.iter().filter(|o| o.len() > n).collect();
        }
        let Some(first) = fitting.first() else {
            continue;
        };
        let short_name = call
            .callee
            .name
            .rsplit("::")
            .next()
            .unwrap_or(call.callee.name)
            .to_ascii_lowercase();
        for (i, arg) in call.args.iter().enumerate() {
            let param = &first[i];
            if fitting.iter().any(|o| &o[i] != param) {
                continue;
            }
            let text = &masked[arg.clone()];
            let hide = param.len() == 1
                || param.starts_with('_')
                || says_it(text, param)
                || (n == 1 && short_name.ends_with(&param.to_ascii_lowercase()));
            if hide || arg.is_empty() {
                continue;
            }
            out.push(Hint {
                offset: arg.start,
                label: format!("{param}:"),
                literal: is_literal(text),
            });
        }
    }
    out.sort_by_key(|h| h.offset);
    out
}

// ---- the lookups, per language --------------------------------------------------

/// `text` with comments and the inside of string literals blanked (quotes
/// kept, so a string argument still reads as a literal).
pub fn mask(text: &str) -> String {
    let masked = crate::sampler::cursor::mask_comments(text);
    let mut out = masked.into_bytes();
    let mut in_string = false;
    for c in out.iter_mut() {
        match (*c, in_string) {
            (b'"', _) => in_string = !in_string,
            (b'\n', true) => in_string = false,
            (_, true) if c.is_ascii() => *c = b' ',
            _ => {}
        }
    }
    // Only ASCII bytes inside strings were replaced; a multi-byte
    // character in a string is left whole.
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

type Table = std::collections::HashMap<String, Vec<Vec<String>>>;

fn add(table: &mut Table, name: &str, signature: &str) {
    let params = parameter_names(signature);
    if !params.is_empty() {
        table.entry(name.to_string()).or_default().push(params);
    }
}

/// The parameter names of each overload, or `None` if there is none.
fn names_of(found: &[Function]) -> Option<Vec<Vec<String>>> {
    let names = found.iter().map(|f| parameter_names(&f.signature));
    (!found.is_empty()).then(|| names.collect())
}

/// Hints in a Lapis file: calls of its own functions, its package's and
/// its imports' (`pkg::f`), and of the built-ins (with the population and
/// batch context functions), which a function of the same name replaces.
pub fn kernel_hints(functions: &Functions, text: &str, within: Range<usize>) -> Vec<Hint> {
    use laplace_sampler_syntax::editor::{batch_builtins, builtins, population_builtins};
    let mut table = Table::new();
    for b in builtins()
        .into_iter()
        .chain(population_builtins())
        .chain(batch_builtins())
    {
        for sig in b.signatures {
            add(&mut table, b.name, sig);
        }
    }
    let masked = mask(text);
    hints(&masked, within, &|c: &Callee| {
        names_of(&functions.named(c.name)).or_else(|| table.get(c.name).cloned())
    })
}

/// Hints in a `.lapsampler`: the density lines of its target,
/// `./file.lapis::f(...)` (from that file's functions) and `pkg::f(...)`
/// (an imported kernel or model package's).
pub fn sampler_hints(functions: &Functions, text: &str, within: Range<usize>) -> Vec<Hint> {
    hints(&mask(text), within, &|c: &Callee| {
        c.name
            .contains("::")
            .then(|| functions.named(c.name))
            .and_then(|found| names_of(&found))
    })
}

/// Hints in a `.laplace` / `.laplacelib` / `.laplacetest` at `path`: calls
/// of the file's own functions (`f(...)`, and `y ~ f(...)` for an `f_lpdf`
/// / `f_lpmf`) and of its packages' (`pkg::f(...)`).
pub fn laplace_hints(
    path: Option<&std::path::Path>,
    text: &str,
    within: Range<usize>,
) -> Vec<Hint> {
    let functions = crate::functions::Functions::of(path, text);
    let masked = mask(text);
    hints(&masked, within, &|c: &Callee| {
        let (found, variate) = functions.called(c);
        let names: Vec<Vec<String>> = found
            .iter()
            .map(|s| {
                let params = s.params.iter().skip(usize::from(variate));
                params.map(|(n, _)| n.clone()).collect()
            })
            .collect();
        (!names.is_empty()).then_some(names)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_names_from_signatures() {
        assert_eq!(
            parameter_names("real normal_lpdf(real|vector y | real|vector mu, real|vector sigma)"),
            ["y", "mu", "sigma"]
        );
        assert_eq!(
            parameter_names("tuple(real, vector[dim]) log_density_grad_batch(vector[dim] x)"),
            ["x"]
        );
        assert_eq!(parameter_names("vector jump(vector x, real s)"), ["x", "s"]);
        assert_eq!(
            parameter_names("void f(array[] real xs, data matrix K)"),
            ["xs", "K"]
        );
        assert_eq!(parameter_names("real pi()"), Vec::<String>::new());
        assert_eq!(parameter_names("int dim"), Vec::<String>::new());
    }

    /// `(label, text at the hint)` for every hint in `src`.
    fn shown(src: &str, table: &[(&str, &[&str])]) -> Vec<(String, String)> {
        let lookup = |c: &Callee| -> Option<Vec<Vec<String>>> {
            let name = if c.tilde {
                format!("{}_lpdf", c.name)
            } else {
                c.name.to_string()
            };
            let mut found: Vec<Vec<String>> = table
                .iter()
                .filter(|(n, _)| *n == name)
                .map(|(_, ps)| ps.iter().map(|p| p.to_string()).collect())
                .collect();
            if c.tilde {
                for o in &mut found {
                    o.remove(0);
                }
            }
            (!found.is_empty()).then_some(found)
        };
        hints(src, 0..src.len(), &lookup)
            .into_iter()
            .map(|h| {
                let rest = &src[h.offset..];
                let end = rest.find([',', ')', '|']).unwrap_or(rest.len());
                (h.label, rest[..end].trim().to_string())
            })
            .collect()
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    const NORMAL: (&str, &[&str]) = ("normal_lpdf", &["y", "mu", "sigma"]);

    #[test]
    fn arguments_get_their_parameter_names() {
        assert_eq!(
            shown("real l = normal_lpdf(q | 0, 2 * s);", &[NORMAL]),
            pairs(&[("mu:", "0"), ("sigma:", "2 * s")])
        );
        // Nested calls each get their own.
        let t: &[(&str, &[&str])] = &[NORMAL, ("scale", &["value", "factor"])];
        assert_eq!(
            shown("normal_lpdf(z | scale(m, 2), 1)", t),
            pairs(&[
                ("mu:", "scale(m"),
                ("value:", "m"),
                ("factor:", "2"),
                ("sigma:", "1")
            ])
        );
        // `||` is an operator, not the bar: two arguments, not three (the
        // helper shows each hint's text up to the next `|`).
        let t: &[(&str, &[&str])] = &[("f", &["cond", "other_flag"])];
        assert_eq!(
            shown("f(a || b, c)", t),
            pairs(&[("cond:", "a"), ("other_flag:", "c")])
        );
    }

    #[test]
    fn hints_are_left_out_where_rust_analyzer_leaves_them_out() {
        let t: &[(&str, &[&str])] = &[NORMAL, ("log_mu", &["mu"]), ("g", &["mu", "_tmp", "sigma"])];
        // The argument already says it: `mu`, `prior_mu`, `mu_hat`, `p.mu`.
        assert_eq!(shown("normal_lpdf(y | mu, prior_sigma)", t), vec![]);
        assert_eq!(shown("g(mu_hat, 1, theta.sigma)", t), vec![]);
        // The parameter is the argument's name with a part added.
        let t2: &[(&str, &[&str])] = &[("move", &["q_new"]), ("h", &["prior_beta", "count"])];
        assert_eq!(shown("move(q); h(beta, n)", t2), pairs(&[("count:", "n")]));
        // One-letter and `_` parameters; one parameter named in the function.
        assert_eq!(shown("log_mu(m)", t), vec![]);
        assert_eq!(
            shown("g(1, 2, 3)", t),
            pairs(&[("mu:", "1"), ("sigma:", "3")])
        );
        // Unknown callees, empty calls, unclosed calls.
        assert_eq!(shown("h(1, 2); k(); normal_lpdf(y | 1, 2", t), vec![]);
    }

    #[test]
    fn definitions_are_not_calls() {
        let t: &[(&str, &[&str])] = &[("f", &["a1", "b1"])];
        for src in [
            "real f(real a, real b) { return a; }",
            "vector[2] f(real a, real b) { }",
            "array[] real f(real a, real b) { }",
            "tuple(real, int) f(real a, real b) { }",
            "void f(data real a, real b);",
        ] {
            assert_eq!(shown(src, t), vec![], "{src}");
        }
        // But a call after `)` of a condition is a call.
        assert_eq!(
            shown("if (c) x = f(1, 2);", t),
            pairs(&[("a1:", "1"), ("b1:", "2")])
        );
    }

    #[test]
    fn overloads_must_agree() {
        let t: &[(&str, &[&str])] = &[
            ("f", &["lo", "hi"]),
            ("f", &["lo", "width"]),
            ("f", &["only"]),
        ];
        assert_eq!(shown("f(0, 1)", t), pairs(&[("lo:", "0")]));
        assert_eq!(shown("f(5)", t), pairs(&[("only:", "5")]));
    }

    #[test]
    fn sampling_statements_and_qualified_callees() {
        let t: &[(&str, &[&str])] = &[
            ("skewed_lpdf", &["y", "loc", "scale"]),
            ("stats::mean_of", &["values", "weights"]),
            ("./model.lapis::lik", &["design", "y", "beta"]),
        ];
        assert_eq!(
            shown("y ~ skewed(0, 2);", t),
            pairs(&[("loc:", "0"), ("scale:", "2")])
        );
        assert_eq!(
            shown("real m = stats::mean_of(v, w);", t),
            pairs(&[("values:", "v"), ("weights:", "w")])
        );
        assert_eq!(
            shown("log_likelihood = ./model.lapis::lik(D, t, b);", t),
            pairs(&[("design:", "D"), ("beta:", "b")])
        );
    }

    #[test]
    fn literals_are_marked() {
        let t: &[(&str, &[&str])] = &[("f", &["count", "scale", "name", "on", "expr"])];
        let src = r#"f(10, -2.5e-3, "s", true, a + 1)"#;
        let lit: Vec<bool> = hints(src, 0..src.len(), &|_| {
            Some(vec![t[0].1.iter().map(|s| s.to_string()).collect()])
        })
        .iter()
        .map(|h| h.literal)
        .collect();
        assert_eq!(lit, [true, true, true, true, false]);
    }

    #[test]
    fn an_unfinished_call_keeps_its_hints() {
        // Two arguments of three: named as they will be, not left bare
        // until the last one is written.
        assert_eq!(
            shown("normal_lpdf(q | 0)", &[NORMAL]),
            pairs(&[("mu:", "0")])
        );
        // More arguments than any overload takes: nothing.
        assert_eq!(shown("normal_lpdf(q | 0, 1, 2)", &[NORMAL]), vec![]);
        // An exact overload wins over a longer one.
        let t: &[(&str, &[&str])] = &[("f", &["only"]), ("f", &["first", "second"])];
        assert_eq!(shown("f(0)", t), pairs(&[("only:", "0")]));
    }

    /// A target line naming a model package's function (JAX step 7), and
    /// one naming a local file's.
    #[test]
    fn sampler_hints_from_a_model_package_and_a_local_file() {
        use laplace::manifest::PackageKind;
        use laplace::resolve::lockfile::{write_lockfile, LockedPackage, Lockfile};
        use laplace_sampler_syntax::editor::Project;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let pkg = root.join("regress");
        std::fs::create_dir_all(pkg.join("models")).unwrap();
        std::fs::write(
            pkg.join("laplace.toml"),
            "name = \"regress\"\nversion = \"0.1.0\"\nkind = \"models\"\nlaplace = \">=0.5\"\n",
        )
        .unwrap();
        std::fs::write(
            pkg.join("models/linear.lapis"),
            "functions {\n  real coef_prior(vector coefs) { return normal_lpdf(coefs | 0, 10); }\n  \
             real lik(matrix design, vector obs, vector coefs) { return normal_lpdf(obs | design * coefs, 1); }\n}\n",
        )
        .unwrap();
        let dir = root.join("project");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("local.lapis"),
            "functions {\n  real noise(real level) { return -level; }\n}\n",
        )
        .unwrap();
        let lock = Lockfile {
            root: vec!["regress".into()],
            packages: vec![LockedPackage {
                kind: PackageKind::Models,
                ..LockedPackage::leaf("regress", "0.1.0", "sha256:0", "path+../regress")
            }],
        };
        write_lockfile(&dir.join("laplace.lock"), &lock).unwrap();
        let project = Project {
            dir: dir.clone(),
            cache_root: root.join("cache"),
        };
        let src = "sampler s {\n  library { import regress }\n  target {\n    \
                   log_prior = regress::coef_prior(beta);\n    \
                   log_likelihood = regress::lik(X, y, beta);\n    \
                   log_density = ./local.lapis::noise(0.5);\n  }\n}\n";
        let path = dir.join("s.lapsampler");
        let functions =
            Functions::in_project(crate::sampler::Language::Sampler, &path, src, project);
        let got: Vec<(String, String)> = sampler_hints(&functions, src, 0..src.len())
            .into_iter()
            .map(|h| {
                let rest = &src[h.offset..];
                (h.label, rest[..rest.find([',', ')']).unwrap()].to_string())
            })
            .collect();
        assert_eq!(
            got,
            pairs(&[
                ("coefs:", "beta"),
                ("design:", "X"),
                ("obs:", "y"),
                ("coefs:", "beta"),
                ("level:", "0.5"),
            ])
        );
    }
}
