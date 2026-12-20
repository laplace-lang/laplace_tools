//! Hover, completion, go-to-definition and signature help for `.lapis`
//! and `.lapsampler` (Phase 3). What is shown comes from the editor API,
//! from the tables the checker uses: `builtins()`, `combinators()` and
//! `kernel_index()`. This module finds what is under the cursor
//! (`cursor`) and formats it.
//!
//! The sampler extensions (experimental; Ext Phase 2) add, from the same
//! API and with its doc text:
//! - the population context (`population_builtins()`), only inside a
//!   `uses population` kernel;
//! - `@warmup`, `array[]` and every `@adapt` tag and argument;
//! - the `init { }`, `population { }` and `shared_archive { }` settings and
//!   the top-level `hessian`;
//! - statistic names in `@adapt(..., stat = "...")`;
//! - signature help for kernel built-ins and `optimize(...)`.
//!
//! Functions here are pure (text, offset, index in; answer out). The
//! backend loads the index and converts offsets to LSP positions.

use std::ops::Range;
use std::path::{Path, PathBuf};

use laplace_sampler_syntax::editor::{
    adapt_tags, batch_builtins, builtins, combinators, kernel_index, population_builtins,
    population_settings, shared_archive_settings, target_parts, AdaptTag, Builtin, BuiltinKind,
    Combinator, KernelEntry, KernelOrigin, KernelSetting, PopulationSetting, Project, TargetPart,
    ADAPT_DOC, ARRAY_DOC, BATCHES_DOC, JAX_MARKER_DOC, POPULATION_DOC, SHARED_ARCHIVE_DOC,
    TARGET_DOC, WARMUP_DOC,
};
// The B1 sampler tables are public in `symbols` but not re-exported by
// `editor` at the pinned commit (re-export: laplace `editor-api/ext-symbols`).
use laplace_sampler_syntax::symbols::{init_items, init_settings, sampler_settings, InitItem};

use laplace_sampler_syntax::builtin_kernels::BuiltIn;

use super::cursor::{self, Token, TokenKind};
use super::functions::Functions;
use super::model::Model;
use super::{project_for, Language};

/// The kernels a `.lapsampler` can name, and its directory (local kernel
/// paths are relative to it).
pub struct Index {
    pub dir: PathBuf,
    pub kernels: Vec<KernelEntry>,
}

impl Index {
    /// The index for a `.lapsampler` at `path`, in its project
    /// ([`project_for`]). Reads laplace.lock, the installed packages and
    /// the project's `.lapis` files: call it off the async executor.
    pub fn for_document(path: &Path) -> Index {
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        Index::load(dir, &project_for(dir))
    }

    /// The index for a `.lapsampler` in `dir`, in `project`.
    pub fn load(dir: &Path, project: &Project) -> Index {
        let (kernels, _problems) = kernel_index(project, dir);
        Index {
            dir: dir.to_path_buf(),
            kernels,
        }
    }

    /// The kernel a token names: a built-in or `pkg::name` by name, a path
    /// by the file it resolves to.
    pub fn find(&self, token: &Token) -> Option<&KernelEntry> {
        match token.kind {
            TokenKind::Path => {
                let file = self.dir.join(&token.text).canonicalize().ok()?;
                self.kernels.iter().find(|k| {
                    k.origin == KernelOrigin::Local
                        && k.file.as_ref().and_then(|f| f.canonicalize().ok()) == Some(file.clone())
                })
            }
            TokenKind::Name => self.kernels.iter().find(|k| k.name == token.text),
            TokenKind::Other => None,
        }
    }
}

fn builtin(name: &str) -> Option<Builtin> {
    builtins().into_iter().find(|b| b.name == name)
}

fn combinator(name: &str) -> Option<&'static Combinator> {
    combinators().iter().find(|c| c.name == name)
}

fn population_builtin(name: &str) -> Option<Builtin> {
    population_builtins().into_iter().find(|b| b.name == name)
}

fn optimize_item() -> &'static InitItem {
    init_items()
        .iter()
        .find(|i| i.name == "optimize")
        .expect("optimize is an init item")
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The words of `masked` that are identifiers, with their byte offsets.
fn words(masked: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in masked
        .char_indices()
        .chain(std::iter::once((masked.len(), ' ')))
    {
        match (start, is_ident_char(c)) {
            (None, true) => start = Some(i),
            (Some(st), false) => {
                out.push((st, &masked[st..i]));
                start = None;
            }
            _ => {}
        }
    }
    out.into_iter()
}

/// A kernel header, `kernel <name> [: jax[(word)]] [uses <context>] {`.
#[derive(Debug, PartialEq)]
struct Header {
    /// From `kernel` to the end of the last word before `{`.
    range: Range<usize>,
    /// From `:` to the end of the marker (`jax` or its `)`).
    marker: Option<Range<usize>>,
    /// The word after `uses`, and the range of `uses <word>`.
    context: Option<(String, Range<usize>)>,
}

/// The file's kernel header, if it has one of the form [`Header`] reads.
/// A header may be split over lines; comments are already masked.
fn kernel_header(masked: &str) -> Option<Header> {
    let b = masked.as_bytes();
    for (start, w) in words(masked) {
        if w != "kernel" || !cursor::sections(masked, start).is_empty() {
            continue;
        }
        // The header's tokens up to `{`: identifiers and `:`, `(`, `)`.
        let mut toks: Vec<(Range<usize>, &str)> = vec![];
        let mut i = start + w.len();
        let ok = loop {
            match b.get(i) {
                None => break false,
                Some(b'{') => break true,
                Some(c) if c.is_ascii_whitespace() => i += 1,
                Some(b':' | b'(' | b')') => {
                    toks.push((i..i + 1, &masked[i..i + 1]));
                    i += 1;
                }
                Some(c) if is_ident_char(*c as char) => {
                    let e = masked[i..]
                        .find(|c: char| !is_ident_char(c))
                        .map_or(masked.len(), |e| i + e);
                    toks.push((i..e, &masked[i..e]));
                    i = e;
                }
                Some(_) => break false,
            }
        };
        if !ok
            || toks.is_empty()
            || !toks[0]
                .1
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        {
            continue;
        }
        let mut t = 1;
        let mut marker = None;
        if toks.get(t).map(|x| x.1) == Some(":") && toks.get(t + 1).is_some_and(|x| x.1 == "jax") {
            let from = toks[t].0.start;
            t += 2;
            let mut end = toks[t - 1].0.end;
            if toks.get(t).map(|x| x.1) == Some("(") && toks.get(t + 2).map(|x| x.1) == Some(")") {
                end = toks[t + 2].0.end;
                t += 3;
            }
            marker = Some(from..end);
        }
        let mut context = None;
        if toks.get(t).map(|x| x.1) == Some("uses") {
            if let Some(word) = toks.get(t + 1) {
                context = Some((word.1.to_string(), toks[t].0.start..word.0.end));
                t += 2;
            }
        }
        if t != toks.len() {
            continue;
        }
        return Some(Header {
            range: start..toks[t - 1].0.end,
            marker,
            context,
        });
    }
    None
}

/// The header of a `uses <context>` kernel: from `kernel` to the end of
/// the context word.
fn context_header(masked: &str, context: &str) -> Option<Range<usize>> {
    let h = kernel_header(masked)?;
    let (word, range) = h.context?;
    (word == context).then_some(h.range.start..range.end)
}

/// `offset` is inside the body of a `uses <context>` kernel (its own
/// blocks, `functions { }` included), where that context's names are
/// defined. Not in a top-level `functions { }` (A5), not in tuning
/// defaults.
fn in_context_kernel(masked: &str, offset: usize, context: &str) -> bool {
    let Some(header) = context_header(masked, context) else {
        return false;
    };
    let sections = cursor::sections(masked, offset);
    offset > header.end
        && sections.first().map(String::as_str) == Some("kernel")
        && sections.get(1).map(String::as_str) != Some("tuning")
}

fn in_population_kernel(masked: &str, offset: usize) -> bool {
    in_context_kernel(masked, offset, "population")
}

fn in_batch_kernel(masked: &str, offset: usize) -> bool {
    in_context_kernel(masked, offset, "batches")
}

fn batch_builtin(name: &str) -> Option<Builtin> {
    batch_builtins().into_iter().find(|b| b.name == name)
}

fn batches_header_markdown() -> String {
    let names: Vec<String> = batch_builtins()
        .iter()
        .flat_map(|b| b.signatures.iter().map(|s| format!("- `{s}`")))
        .collect();
    format!(
        "{}\n\n{BATCHES_DOC}\n\n{}",
        fenced("lapis", &["kernel <name> : jax uses batches { ... }"]),
        names.join("\n")
    )
}

fn population_header_markdown() -> String {
    let names: Vec<String> = population_builtins()
        .iter()
        .flat_map(|b| b.signatures.iter().map(|s| format!("- `{s}`")))
        .collect();
    format!(
        "{}\n\n{POPULATION_DOC}\n\n{}",
        fenced("lapis", &["kernel <name> uses population { ... }"]),
        names.join("\n")
    )
}

fn population_setting_markdown(block: &str, s: &PopulationSetting) -> String {
    let mut md = fenced("lapsampler", &[&format!("{} = {};", s.name, s.default)]);
    md += &format!("\n\n{}", s.doc);
    if !s.words.is_empty() {
        md += &format!(
            "\n\nOne of: {}.",
            s.words
                .iter()
                .map(|w| format!("`{w}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    md += &format!(
        "\n\nDefault: `{}`. A setting of `{block} {{ }}` (experimental).",
        s.default
    );
    md
}

fn optimize_markdown() -> String {
    let o = optimize_item();
    format!("{}\n\n{}", fenced("lapsampler", &[o.signature]), o.doc)
}

// ---- hover -------------------------------------------------------------------

/// Hover text (Markdown) for the name at `offset`, and the byte range it
/// covers. `index` is needed for a `.lapsampler` only.
pub fn hover(
    language: Language,
    text: &str,
    offset: usize,
    index: Option<&Index>,
) -> Option<(Range<usize>, String)> {
    let masked = cursor::mask_comments(text);
    let token = match language {
        // Kernel code is expressions: a name ends at any non-identifier
        // character (`others_lp[r1]`, `array[]`, `a*b`), not only at the
        // sampler's separators.
        Language::Kernel => kernel_token_at(&masked, offset)?,
        Language::Sampler => cursor::token_at(&masked, offset)?,
    };
    let markdown = match language {
        Language::Kernel => kernel_hover(&masked, &token)?,
        Language::Sampler => sampler_hover(&masked, &token, index?)?,
    };
    Some((token.range, markdown))
}

/// The identifier around `offset` in kernel code (with a leading `@` for
/// a tag), as a [`TokenKind::Name`] token.
fn kernel_token_at(masked: &str, offset: usize) -> Option<Token> {
    let b = masked.as_bytes();
    let offset = offset.min(b.len());
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut start = offset;
    while start > 0 && ident(b[start - 1]) {
        start -= 1;
    }
    let mut end = offset;
    while end < b.len() && ident(b[end]) {
        end += 1;
    }
    if start == end || b[start].is_ascii_digit() {
        return None;
    }
    if start > 0 && b[start - 1] == b'@' {
        start -= 1;
    }
    Some(Token {
        kind: TokenKind::Name,
        range: start..end,
        text: masked[start..end].to_string(),
    })
}

fn kernel_hover(masked: &str, token: &Token) -> Option<String> {
    if token.kind != TokenKind::Name {
        return None;
    }
    if token.text == "@adapt" {
        return Some(adapt_markdown());
    }
    // Extensions A4: `@warmup` on a state field, `array[] T`.
    if token.text == "@warmup" {
        return Some(WARMUP_DOC.to_string());
    }
    if token.text == "array" && masked[token.range.end..].trim_start().starts_with('[') {
        let after = masked[token.range.end..].trim_start()[1..].trim_start();
        if after.starts_with(']') || after.starts_with("<=") {
            return Some(ARRAY_DOC.to_string());
        }
    }
    // The kernel header: `: jax(float32)` (JAX steps 1 and 8), `uses
    // population` (extensions C2), `uses batches` (JAX step 9).
    if let Some(h) = kernel_header(masked) {
        if h.marker
            .as_ref()
            .is_some_and(|m| m.contains(&token.range.start))
        {
            return Some(JAX_MARKER_DOC.to_string());
        }
        if let Some((word, range)) = &h.context {
            if range.contains(&token.range.start) {
                match word.as_str() {
                    "population" => return Some(population_header_markdown()),
                    "batches" => return Some(batches_header_markdown()),
                    _ => {}
                }
            }
        }
    }
    if let Some(tag) = adapt_tag_at(masked, token.range.start) {
        // The tag's name or any of its arguments (target_accept, stat,
        // target, increases, gain; from, factor): that tag's doc.
        return adapt_tags()
            .iter()
            .find(|t| t.name == tag)
            .map(adapt_tag_markdown);
    }
    if in_population_kernel(masked, token.range.start) {
        if let Some(b) = population_builtin(&token.text) {
            return Some(builtin_markdown(&b));
        }
    }
    if in_batch_kernel(masked, token.range.start) {
        if let Some(b) = batch_builtin(&token.text) {
            return Some(builtin_markdown(&b));
        }
    }
    if defines_function(masked, &token.text) {
        return Some(format!(
            "`{}` is this kernel's own function (its `functions {{ }}` block), which \
             replaces the library function of the same name inside this kernel.",
            token.text
        ));
    }
    Some(builtin_markdown(&builtin(&token.text)?))
}

/// Where the `@adapt(` around `offset` opens: the byte just after its
/// `(`, if the cursor is inside the parentheses of an `@adapt(...)` tag.
fn adapt_tag_open(masked: &str, offset: usize) -> Option<usize> {
    let before = &masked[..offset];
    let at = before.rfind("@adapt")?;
    let between = &before[at + "@adapt".len()..];
    let open = between.find('(')?;
    (between[..open].trim().is_empty() && !between.contains([')', ';']))
        .then_some(at + "@adapt".len() + open + 1)
}

/// The kind of the `@adapt(...)` tag around `offset` (`step_size`,
/// `metric`, `trajectory_length`: its first word).
fn adapt_tag_at(masked: &str, offset: usize) -> Option<String> {
    let open = adapt_tag_open(masked, offset)?;
    let kind: String = masked[open..]
        .trim_start()
        .chars()
        .take_while(|c| is_ident_char(*c))
        .collect();
    Some(kind)
}

/// `masked` defines a function called `name`: `<return type> name(`, the
/// return type ending in a type keyword, a size (`vector[n]`) or a tuple
/// (`tuple(real, vector)`). A call follows an operator, `=`, `(`, `,` or
/// `return` instead.
fn defines_function(masked: &str, name: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    masked.match_indices(name).any(|(i, _)| {
        let (before, after) = (&masked[..i], &masked[i + name.len()..]);
        if before.ends_with(ident)
            || after.starts_with(ident)
            || !after.trim_start().starts_with('(')
        {
            return false;
        }
        let before = before.trim_end();
        if before.ends_with(']') {
            return true;
        }
        if before.ends_with(')') {
            // the closing parenthesis of `tuple(...)`
            let open = before.rfind('(').unwrap_or(0);
            return before[..open].trim_end().ends_with("tuple");
        }
        let word = before
            .rsplit(|c: char| !ident(c))
            .next()
            .unwrap_or_default();
        matches!(word, "real" | "int" | "vector" | "matrix" | "void")
    })
}

fn adapt_markdown() -> String {
    let mut md = ADAPT_DOC.to_string();
    for t in adapt_tags() {
        let first = t.doc.split("\n\n").next().unwrap_or_default();
        md += &format!("\n\n**`@adapt({})`**: {first}", t.name);
    }
    md += "\n\nHover a tag's name for its schedule and details.";
    md
}

fn adapt_tag_markdown(t: &AdaptTag) -> String {
    format!("{}\n\n{}", fenced("lapis", &[t.signature]), t.doc)
}

fn sampler_hover(masked: &str, token: &Token, index: &Index) -> Option<String> {
    if let Some(md) = sampler_extension_hover(masked, token) {
        return Some(md);
    }
    // A setting: `name =` inside a kernel call or adapt().
    if token.kind == TokenKind::Name && cursor::next_char(masked, token.range.end) == Some('=') {
        let line = cursor::kernel_line_start(masked, token.range.start);
        let call = cursor::enclosing_call(masked, line, token.range.start)?;
        if let Some(c) = combinator(&call.callee.text) {
            return c
                .settings
                .contains(&token.text.as_str())
                .then(|| combinator_setting_markdown(c, &token.text));
        }
        let kernel = index.find(&call.callee)?;
        let setting = kernel.settings.iter().find(|s| s.name == token.text)?;
        return Some(setting_markdown(kernel, setting));
    }
    if token.kind == TokenKind::Name && cursor::next_char(masked, token.range.end) == Some('(') {
        if let Some(c) = combinator(&token.text) {
            return Some(combinator_markdown(c));
        }
    }
    Some(kernel_markdown(index.find(token)?))
}

/// Hover on the experimental sampler sections and settings (extensions B1
/// and C2): `init { optimize(...); metric = ...; }`, top-level `hessian =`,
/// `population { ... shared_archive { ... } }`. `None` leaves the token to
/// the kernel-line hover.
fn sampler_extension_hover(masked: &str, token: &Token) -> Option<String> {
    if token.kind != TokenKind::Name {
        return None;
    }
    let sections = cursor::sections(masked, token.range.start);
    let inner: Vec<&str> = sections.iter().map(String::as_str).collect();
    let next = cursor::next_char(masked, token.range.end);
    let name = token.text.as_str();
    match (inner.as_slice(), name, next) {
        // Section keywords.
        (["sampler"], "population", Some('{')) => Some(POPULATION_DOC.to_string()),
        // target { } (JAX steps 5 and 9) and its parts.
        (["sampler"], "target", Some('{')) => Some(TARGET_DOC.to_string()),
        (["sampler", "target"], _, Some('{' | '='))
        | (["sampler", "target", "data"], _, Some('(')) => {
            let inside = inner.last().copied().unwrap_or_default();
            target_part(name, inside).map(target_part_markdown)
        }
        (["sampler"], "init", Some('{')) => Some(optimize_markdown()),
        (["sampler", "population"], "shared_archive", Some('{')) => {
            Some(SHARED_ARCHIVE_DOC.to_string())
        }
        // init { optimize(...); metric = ...; }: the optimize item documents
        // its arguments and the init settings.
        (["sampler", "init"], "optimize", Some('(')) => Some(optimize_markdown()),
        (["sampler", "init"], _, Some('=')) => {
            let known = optimize_item().settings.iter().any(|(n, _)| *n == name)
                || init_settings().iter().any(|(n, _)| *n == name);
            known.then(optimize_markdown)
        }
        (["sampler", "population"], _, Some('=')) => population_settings()
            .iter()
            .find(|s| s.name == name)
            .map(|s| population_setting_markdown("population", s)),
        (["sampler", "population", "shared_archive"], _, Some('=')) => shared_archive_settings()
            .iter()
            .find(|s| s.name == name)
            .map(|s| population_setting_markdown("shared_archive", s)),
        (["sampler"], _, Some('=')) => {
            sampler_settings().iter().find(|s| s.name == name).map(|s| {
                format!(
                    "{}\n\n{}",
                    fenced(
                        "lapsampler",
                        &[&format!("{} = {};", s.name, s.words.join(" | "))]
                    ),
                    s.doc
                )
            })
        }
        _ => None,
    }
}

fn fenced(language: &str, lines: &[&str]) -> String {
    format!("```{language}\n{}\n```", lines.join("\n"))
}

pub fn builtin_markdown(b: &Builtin) -> String {
    let mut md = fenced("lapis", b.signatures);
    md += &format!("\n\n{}", b.doc);
    if b.rng != "none" {
        md += &format!("\n\n*Random numbers:* {}", b.rng);
    }
    if !b.needs_chain {
        md += "\n\n*Also allowed in tuning defaults.*";
    }
    md
}

pub fn combinator_markdown(c: &Combinator) -> String {
    let mut md = fenced("lapsampler", &[c.signature]);
    md += &format!("\n\n{}", c.doc);
    md
}

fn combinator_setting_markdown(c: &Combinator, name: &str) -> String {
    format!(
        "{}\n\nA setting of `{}()`: {}",
        fenced("lapsampler", &[&format!("{name} = ...")]),
        c.name,
        c.doc
    )
}

fn origin_text(k: &KernelEntry) -> String {
    match &k.origin {
        KernelOrigin::BuiltIn => "built-in kernel".to_string(),
        KernelOrigin::Package { package, version } => {
            format!("kernel package `{package}` {version}")
        }
        KernelOrigin::Local => "local kernel file".to_string(),
    }
}

pub fn kernel_markdown(k: &KernelEntry) -> String {
    match &k.error {
        Some(e) => format!(
            "**{}**, {}: does not check\n\n{}",
            k.name,
            origin_text(k),
            fenced("text", &[e])
        ),
        None => fenced("text", &[k.doc.trim_end()]),
    }
}

fn setting_markdown(k: &KernelEntry, s: &KernelSetting) -> String {
    let decl = match (&s.decl, &s.default) {
        (Some(d), _) => d.clone(),
        (None, Some(v)) => format!("{} = {v}", s.name),
        (None, None) => s.name.clone(),
    };
    let mut md = fenced("lapis", &[&decl]);
    if let Some(a) = &s.adapt {
        md += &format!("\n\n`{a}`");
    }
    if let Some(d) = &s.doc {
        md += &format!("\n\n{d}");
    }
    md += &format!("\n\nA setting of `{}` ({}).", k.name, origin_text(k));
    md
}

// ---- completion --------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// A `.lapis` context value.
    Value,
    /// A `.lapis` function, or a `.lapsampler` kernel.
    Function,
    /// A terminal, a combinator, `block` or `rest`.
    Keyword,
    /// A setting inside a call.
    Setting,
    /// A model parameter inside `block(...)`.
    Parameter,
}

/// One completion: `insert` is a snippet that replaces `replace` (the word
/// typed so far).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    pub detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    pub insert: String,
    pub replace: Range<usize>,
    /// Kernels first, then combinators.
    pub sort: String,
}

/// Escape snippet syntax in literal text.
fn literal(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('$', "\\$")
        .replace('}', "\\}")
}

/// What to offer at `offset`. `index` is needed for a `.lapsampler` only.
pub fn completion(
    language: Language,
    text: &str,
    offset: usize,
    index: Option<&Index>,
    model: Option<&Model>,
) -> Vec<Item> {
    if cursor::in_comment(text, offset) {
        return vec![];
    }
    let masked = cursor::mask_comments(text);
    let start = cursor::token_start(&masked, offset);
    let replace = start..offset;
    match language {
        Language::Kernel => kernel_completion(&masked, offset, replace),
        Language::Sampler => match index {
            Some(index) => sampler_completion(&masked, offset, replace, index, model),
            None => vec![],
        },
    }
}

/// The statistic names a kernel reports: the first argument of each
/// `stat("name", ...)` call, in order of first appearance.
fn reported_stats(masked: &str) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for (i, w) in words(masked) {
        if w != "stat" || masked[..i].ends_with(|c: char| c == '.' || is_ident_char(c)) {
            continue;
        }
        let rest = masked[i + w.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('(') else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some(end) = rest.find(['"', '\n']) {
            let name = &rest[..end];
            if !name.is_empty() && !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// Inside `@adapt(..., stat = "|`: the statistics this kernel reports
/// (extensions A3). `Some` (possibly empty) when the cursor is at that
/// value, so nothing else is offered there.
fn stat_name_completion(masked: &str, offset: usize) -> Option<Vec<Item>> {
    let open = adapt_tag_open(masked, offset)?;
    let arg_start = masked[open..offset]
        .rfind(',')
        .map_or(open, |c| open + c + 1);
    let arg = &masked[arg_start..offset];
    let (name, value) = arg.split_once('=')?;
    if name.trim() != "stat" {
        return None;
    }
    let value_start = offset - value.trim_start().len();
    let value = &masked[value_start..offset];
    let (quoted, typed) = match value.strip_prefix('"') {
        Some(t) => (true, t),
        None => (false, value),
    };
    if !typed.chars().all(is_ident_char) {
        return Some(vec![]);
    }
    let replace = offset - typed.len()..offset;
    // With auto-closed quotes the closing `"` is already there.
    let closed = masked[offset..].starts_with('"');
    Some(
        reported_stats(masked)
            .into_iter()
            .map(|n| Item {
                label: n.clone(),
                kind: ItemKind::Value,
                detail: Some(format!("stat(\"{n}\", ...) in this kernel")),
                documentation: None,
                insert: match (quoted, closed) {
                    (true, true) => literal(&n),
                    (true, false) => format!("{}\"", literal(&n)),
                    (false, _) => format!("\"{}\"", literal(&n)),
                },
                replace: replace.clone(),
                sort: format!("0{n}"),
            })
            .collect(),
    )
}

/// The cursor is inside a `"..."` on its line.
fn in_string(masked: &str, offset: usize) -> bool {
    let line = masked[..offset].rfind('\n').map_or(0, |i| i + 1);
    masked[line..offset].matches('"').count() % 2 == 1
}

fn builtin_item(b: &Builtin, replace: Range<usize>) -> Item {
    Item {
        label: b.name.to_string(),
        kind: match b.kind {
            BuiltinKind::Value => ItemKind::Value,
            BuiltinKind::Function => ItemKind::Function,
            BuiltinKind::Terminal => ItemKind::Keyword,
        },
        detail: Some(b.signatures.join("  |  ")),
        documentation: Some(builtin_markdown(b)),
        insert: match b.kind {
            BuiltinKind::Value => b.name.to_string(),
            _ => format!("{}($0)", b.name),
        },
        replace,
        sort: format!("0{}", b.name),
    }
}

/// Built-ins, in any block of the kernel: in `tuning { }` only those a
/// tuning default may use. In a `uses population` kernel, also the
/// population context values (never in an ordinary kernel, where those
/// names are the user's own). Inside `@adapt(..., stat = "`, the
/// statistics the kernel reports.
fn kernel_completion(masked: &str, offset: usize, replace: Range<usize>) -> Vec<Item> {
    if let Some(items) = stat_name_completion(masked, offset) {
        return items;
    }
    if in_string(masked, offset) {
        return vec![];
    }
    let typed = &masked[replace.clone()];
    if !typed
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return vec![];
    }
    // Not a member: `x.1`.
    if masked[..replace.start].ends_with('.') {
        return vec![];
    }
    let sections = cursor::sections(masked, offset);
    let Some(section) = sections.get(1) else {
        return vec![];
    };
    let mut items: Vec<Item> = builtins()
        .iter()
        .filter(|b| section != "tuning" || !b.needs_chain)
        .map(|b| builtin_item(b, replace.clone()))
        .collect();
    if in_population_kernel(masked, offset) {
        items.extend(
            population_builtins()
                .iter()
                .map(|b| builtin_item(b, replace.clone())),
        );
    }
    if in_batch_kernel(masked, offset) {
        items.extend(
            batch_builtins()
                .iter()
                .map(|b| builtin_item(b, replace.clone())),
        );
    }
    items
}

fn sampler_completion(
    masked: &str,
    offset: usize,
    replace: Range<usize>,
    index: &Index,
    model: Option<&Model>,
) -> Vec<Item> {
    let sections = cursor::sections(masked, offset);
    if let Some(items) = sampler_extension_completion(masked, offset, &replace, &sections) {
        return items;
    }
    if sections.len() != 2 || sections[1] != "kernel" {
        return vec![];
    }
    let line = cursor::kernel_line_start(masked, offset);
    let Some(colon) = cursor::line_colon(masked, line, offset) else {
        // The block side of `block(...) : kernel`: the line's first word,
        // or inside `block(...)` the model's parameters (Q8).
        if masked[line..replace.start].trim().is_empty() {
            return line_targets(replace);
        }
        return match (cursor::enclosing_call(masked, line, offset), model) {
            (Some(call), Some(model)) if call.callee.text == "block" => {
                parameter_items(masked, model, replace)
            }
            _ => vec![],
        };
    };
    let Some(call) = cursor::enclosing_call(masked, colon + 1, offset) else {
        return kernel_items(index, replace);
    };
    let arg = &masked[call.arg_start..offset];
    let has_colon = arg.contains(':') && !arg.contains("::");
    let kernels = match call.callee.text.as_str() {
        "seq" => true,
        "mix" => has_colon,
        "repeat" | "on" => call.arg >= 1,
        "adapt" if call.arg == 0 => true,
        "adapt" => {
            if arg.contains('=') {
                return vec![];
            }
            let given = cursor::named_args(masked, call.open, offset);
            let adapt = combinator("adapt").expect("adapt is a combinator");
            return adapt
                .settings
                .iter()
                .filter(|s| !given.iter().any(|g| g == *s))
                .map(|s| Item {
                    label: s.to_string(),
                    kind: ItemKind::Setting,
                    detail: Some(format!("{s} = ... (adapt)")),
                    documentation: Some(combinator_setting_markdown(adapt, s)),
                    insert: format!("{s} = $0"),
                    replace: replace.clone(),
                    sort: format!("0{s}"),
                })
                .collect();
        }
        "block" => return vec![],
        _ => {
            if arg.contains('=') {
                return vec![];
            }
            let Some(kernel) = index.find(&call.callee) else {
                return vec![];
            };
            let given = cursor::named_args(masked, call.open, offset);
            return kernel
                .settings
                .iter()
                .filter(|s| !given.contains(&s.name))
                .map(|s| setting_item(kernel, s, replace.clone()))
                .collect();
        }
    };
    if kernels {
        kernel_items(index, replace)
    } else {
        vec![]
    }
}

/// The innermost `{ ... }` around `offset`: from just after its `{` to its
/// `}` (or the end of the text).
fn enclosing_block(masked: &str, offset: usize) -> Range<usize> {
    let b = masked.as_bytes();
    let mut depth = 0i64;
    let mut open = 0;
    for i in (0..offset.min(b.len())).rev() {
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth == 0 => {
                open = i + 1;
                break;
            }
            b'{' => depth -= 1,
            _ => {}
        }
    }
    let mut depth = 0i64;
    let mut close = b.len();
    for (i, c) in b.iter().enumerate().skip(offset.min(b.len())) {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 0 => {
                close = i;
                break;
            }
            b'}' => depth -= 1,
            _ => {}
        }
    }
    open..close
}

/// The `name =` settings written directly in `masked[block]` (not in a
/// nested block), except the one in `skip`.
/// The `target { }` part `name` written inside `inside` (`target` or
/// `data`).
fn target_part(name: &str, inside: &str) -> Option<&'static TargetPart> {
    target_parts()
        .iter()
        .find(|p| p.name == name && p.inside == inside)
}

fn target_part_markdown(p: &TargetPart) -> String {
    let form = match p.form {
        " = " => format!("{} = source::f(args);", p.name),
        f => format!("{}{f}", p.name),
    };
    format!("{}\n\n{}", fenced("lapsampler", &[&form]), p.doc)
}

fn target_part_item(p: &TargetPart, replace: &Range<usize>) -> Item {
    let (insert, detail) = match p.form {
        " { }" => (
            format!("{} {{\n\t$0\n}}", p.name),
            format!("{} {{ }}", p.name),
        ),
        "(n) { }" => (
            format!("{}(${{1:100}}) {{\n\t$0\n}}", p.name),
            format!("{}(n) {{ }}", p.name),
        ),
        _ => (
            format!("{} = $0;", p.name),
            format!("{} = source::f(args);", p.name),
        ),
    };
    Item {
        label: p.name.to_string(),
        kind: ItemKind::Keyword,
        detail: Some(detail),
        documentation: Some(target_part_markdown(p)),
        insert,
        replace: replace.clone(),
        sort: format!("0{}", p.name),
    }
}

/// The parts already written directly in `block` (`data {`, `batch(`,
/// `log_prior =`), except the word at `skip`.
fn given_parts(masked: &str, block: Range<usize>, skip: Range<usize>) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i64;
    let b = masked.as_bytes();
    let mut i = block.start;
    while i < block.end {
        match b[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            c if depth == 0
                && is_ident_char(c as char)
                && (i == 0 || !is_ident_char(b[i - 1] as char)) =>
            {
                let e = masked[i..block.end]
                    .find(|c: char| !is_ident_char(c))
                    .map_or(block.end, |e| i + e);
                if !(i..e).contains(&skip.start)
                    && target_parts().iter().any(|p| p.name == &masked[i..e])
                {
                    let next = masked[e..block.end].trim_start().chars().next();
                    if matches!(next, Some('{' | '(' | '=')) {
                        out.push(masked[i..e].to_string());
                    }
                }
                i = e;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn given_settings(masked: &str, block: Range<usize>, skip: Range<usize>) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i64;
    let mut stmt = block.start;
    let b = masked.as_bytes();
    for i in block.clone() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                stmt = i + 1;
            }
            b';' if depth == 0 => {
                if !(stmt..i).contains(&skip.start) {
                    if let Some((name, _)) = masked[stmt..i].split_once('=') {
                        out.push(name.trim().to_string());
                    }
                }
                stmt = i + 1;
            }
            _ => {}
        }
    }
    out
}

fn word_items(words: &[&str], setting: &str, replace: &Range<usize>) -> Vec<Item> {
    words
        .iter()
        .map(|w| Item {
            label: w.to_string(),
            kind: ItemKind::Value,
            detail: Some(format!("{setting} = {w}")),
            documentation: None,
            insert: literal(w),
            replace: replace.clone(),
            sort: format!("0{w}"),
        })
        .collect()
}

fn setting_name_item(name: &str, detail: String, doc: String, replace: &Range<usize>) -> Item {
    Item {
        label: name.to_string(),
        kind: ItemKind::Setting,
        detail: Some(detail),
        documentation: Some(doc),
        insert: format!("{name} = $0;"),
        replace: replace.clone(),
        sort: format!("0{name}"),
    }
}

/// Completion in the experimental sampler sections (extensions B1, C2):
/// `population { }`, `shared_archive { }`, `init { }` and the words after
/// a top-level `hessian =`. `None` elsewhere.
fn sampler_extension_completion(
    masked: &str,
    offset: usize,
    replace: &Range<usize>,
    sections: &[String],
) -> Option<Vec<Item>> {
    let inner: Vec<&str> = sections.iter().map(String::as_str).collect();
    let block = enclosing_block(masked, offset);
    let stmt_start = masked[block.start..offset]
        .rfind([';', '}'])
        .map_or(block.start, |i| block.start + i + 1);
    let stmt = &masked[stmt_start..offset];
    // `name = |`: the setting's words, if it has any.
    let value_of = |stmt: &str| -> Option<String> {
        let (name, value) = stmt.split_once('=')?;
        (value.trim_start().len() == masked[replace.clone()].len()).then(|| name.trim().to_string())
    };
    let typed_word = masked[replace.clone()]
        .chars()
        .all(|c| is_ident_char(c) || c == '-');
    if !typed_word {
        return None;
    }
    match inner.as_slice() {
        ["sampler", "target"] | ["sampler", "target", "data"] => {
            // At the start of a statement: the parts not written yet.
            if !stmt[..stmt.len() - masked[replace.clone()].len()]
                .trim()
                .is_empty()
            {
                return None;
            }
            let inside = inner[inner.len() - 1];
            let given = given_parts(masked, block.clone(), replace.clone());
            Some(
                target_parts()
                    .iter()
                    .filter(|p| p.inside == inside && !given.iter().any(|g| g == p.name))
                    .map(|p| target_part_item(p, replace))
                    .collect(),
            )
        }
        ["sampler"] => {
            let name = value_of(stmt)?;
            let s = sampler_settings().iter().find(|s| s.name == name)?;
            Some(word_items(s.words, s.name, replace))
        }
        ["sampler", block_name @ ("population" | "shared_archive")]
        | ["sampler", "population", block_name @ "shared_archive"] => {
            if *block_name == "shared_archive" && inner.len() == 2 {
                return Some(vec![]);
            }
            let table = if *block_name == "population" {
                population_settings()
            } else {
                shared_archive_settings()
            };
            if stmt.contains('=') {
                let name = value_of(stmt).unwrap_or_default();
                return Some(match table.iter().find(|s| s.name == name) {
                    Some(s) => word_items(s.words, s.name, replace),
                    None => vec![],
                });
            }
            if !stmt[..stmt.len() - masked[replace.clone()].len()]
                .trim()
                .is_empty()
            {
                return Some(vec![]);
            }
            let given = given_settings(masked, block.clone(), replace.clone());
            let mut items: Vec<Item> = table
                .iter()
                .filter(|s| !given.iter().any(|g| g == s.name))
                .map(|s| {
                    setting_name_item(
                        s.name,
                        format!("{} = {}; ({block_name})", s.name, s.default),
                        population_setting_markdown(block_name, s),
                        replace,
                    )
                })
                .collect();
            if *block_name == "population" && !masked[block.clone()].contains("shared_archive") {
                items.push(Item {
                    label: "shared_archive".to_string(),
                    kind: ItemKind::Keyword,
                    detail: Some("shared_archive { initial; thin; max; }".to_string()),
                    documentation: Some(SHARED_ARCHIVE_DOC.to_string()),
                    insert: "shared_archive {\n\t$0\n}".to_string(),
                    replace: replace.clone(),
                    sort: "1shared_archive".to_string(),
                });
            }
            Some(items)
        }
        ["sampler", "init"] => {
            let optimize = optimize_item();
            if let Some(call) = cursor::enclosing_call(masked, stmt_start, offset) {
                if call.callee.text != "optimize" {
                    return Some(vec![]);
                }
                let arg = &masked[call.arg_start..offset];
                if let Some(name) = value_of(arg) {
                    return Some(match optimize.settings.iter().find(|(n, _)| *n == name) {
                        Some((n, words)) => word_items(words, n, replace),
                        None => vec![],
                    });
                }
                if arg.contains('=') {
                    return Some(vec![]);
                }
                let given = cursor::named_args(masked, call.open, offset);
                return Some(
                    optimize
                        .settings
                        .iter()
                        .filter(|(n, _)| !given.iter().any(|g| g == n))
                        .map(|(n, words)| Item {
                            label: n.to_string(),
                            kind: ItemKind::Setting,
                            detail: Some(if words.is_empty() {
                                format!("{n} = ... (optimize)")
                            } else {
                                format!("{n} = {} (optimize)", words.join(" | "))
                            }),
                            documentation: Some(optimize_markdown()),
                            insert: format!("{n} = $0"),
                            replace: replace.clone(),
                            sort: format!("0{n}"),
                        })
                        .collect(),
                );
            }
            if stmt.contains('=') {
                let name = value_of(stmt).unwrap_or_default();
                return Some(match init_settings().iter().find(|(n, _)| *n == name) {
                    Some((n, words)) => word_items(words, n, replace),
                    None => vec![],
                });
            }
            if !stmt[..stmt.len() - masked[replace.clone()].len()]
                .trim()
                .is_empty()
            {
                return Some(vec![]);
            }
            let given = given_settings(masked, block.clone(), replace.clone());
            let mut items = vec![];
            if !masked[block.clone()].contains("optimize") {
                items.push(Item {
                    label: "optimize".to_string(),
                    kind: ItemKind::Keyword,
                    detail: Some(optimize.signature.to_string()),
                    documentation: Some(optimize_markdown()),
                    insert: "optimize($0);".to_string(),
                    replace: replace.clone(),
                    sort: "0optimize".to_string(),
                });
            }
            items.extend(
                init_settings()
                    .iter()
                    .filter(|(n, _)| !given.iter().any(|g| g == n))
                    .map(|(n, words)| {
                        setting_name_item(
                            n,
                            format!("{n} = {}; (init)", words.join(" | ")),
                            optimize_markdown(),
                            replace,
                        )
                    }),
            );
            Some(items)
        }
        _ => None,
    }
}

/// The model's parameters, except those any `block(...)` in the sampler
/// already names: each parameter belongs to exactly one block.
fn parameter_items(masked: &str, model: &Model, replace: Range<usize>) -> Vec<Item> {
    let named = block_names(masked, replace.clone());
    let file = model
        .file
        .file_name()
        .map_or(String::new(), |f| f.to_string_lossy().into_owned());
    model
        .parameters
        .iter()
        .enumerate()
        .filter(|(_, p)| !named.contains(&p.name))
        .map(|(i, p)| Item {
            label: p.name.clone(),
            kind: ItemKind::Parameter,
            detail: Some(format!("{}  ({file})", p.decl)),
            documentation: None,
            insert: literal(&p.name),
            replace: replace.clone(),
            sort: format!("{i:04}"),
        })
        .collect()
}

/// Every name inside a `block(...)` in `masked`, except at `except` (the
/// word being typed).
fn block_names(masked: &str, except: Range<usize>) -> Vec<String> {
    let b = masked.as_bytes();
    let mut names = vec![];
    let mut from = 0;
    while let Some(i) = masked[from..].find("block").map(|i| from + i) {
        from = i + "block".len();
        if i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
            continue;
        }
        let rest = &masked[from..];
        let Some(args) = rest.trim_start().strip_prefix('(') else {
            continue;
        };
        let open = masked.len() - args.len();
        let close = args
            .find([')', ':', '{', '}', '\n'])
            .map_or(masked.len(), |e| open + e);
        let mut j = open;
        for word in masked[open..close].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let start = j;
            j += word.len() + 1;
            if !word.is_empty() && (start..start + word.len()) != except {
                names.push(word.to_string());
            }
        }
    }
    names
}

fn line_targets(replace: Range<usize>) -> Vec<Item> {
    [
        (
            "block",
            "block(${1:param}) : $0",
            "a block of parameters and the kernel that updates it",
        ),
        (
            "rest",
            "rest : $0",
            "every parameter no other line names; the last line",
        ),
    ]
    .into_iter()
    .map(|(label, insert, doc)| Item {
        label: label.to_string(),
        kind: ItemKind::Keyword,
        detail: Some(doc.to_string()),
        documentation: None,
        insert: insert.to_string(),
        replace: replace.clone(),
        sort: format!("0{label}"),
    })
    .collect()
}

/// Every kernel, then the combinators a kernel line may contain.
fn kernel_items(index: &Index, replace: Range<usize>) -> Vec<Item> {
    let kernels = index.kernels.iter().map(|k| Item {
        label: k.name.clone(),
        kind: ItemKind::Function,
        detail: Some(match (&k.error, &k.brief) {
            (Some(_), _) => format!("{}: does not check", origin_text(k)),
            (None, Some(b)) => format!("{}: {b}", origin_text(k)),
            (None, None) => origin_text(k),
        }),
        documentation: Some(kernel_markdown(k)),
        // A built-in needs its parentheses; the others take them only for
        // tuning values.
        insert: match k.origin {
            KernelOrigin::BuiltIn => format!("{}($0)", k.name),
            _ => literal(&k.name),
        },
        replace: replace.clone(),
        sort: format!(
            "{}{}",
            match k.origin {
                KernelOrigin::BuiltIn => 0,
                KernelOrigin::Package { .. } => 1,
                KernelOrigin::Local => 2,
            },
            k.name
        ),
    });
    let combinators = combinators()
        .iter()
        .filter(|c| c.in_kernel_lines)
        .map(|c| Item {
            label: c.name.to_string(),
            kind: ItemKind::Keyword,
            detail: Some(c.signature.to_string()),
            documentation: Some(combinator_markdown(c)),
            insert: format!("{}($0)", c.name),
            replace: replace.clone(),
            sort: format!("3{}", c.name),
        });
    kernels.chain(combinators).collect()
}

fn setting_item(kernel: &KernelEntry, s: &KernelSetting, replace: Range<usize>) -> Item {
    Item {
        label: s.name.clone(),
        kind: ItemKind::Setting,
        detail: Some(match (&s.decl, &s.default) {
            (Some(d), _) => d.clone(),
            (None, Some(v)) => format!("{} = {v}", s.name),
            (None, None) => s.name.clone(),
        }),
        documentation: Some(setting_markdown(kernel, s)),
        insert: match &s.default {
            Some(v) => format!("{} = ${{1:{}}}", s.name, literal(v)),
            None => format!("{} = $0", s.name),
        },
        replace,
        sort: format!("0{}", s.name),
    }
}

// ---- signature help ----------------------------------------------------------

/// One signature: `label`, and each parameter as a byte range of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub label: String,
    /// Markdown.
    pub documentation: Option<String>,
    pub parameters: Vec<(Range<usize>, Option<String>)>,
    pub active: Option<usize>,
}

/// The arguments in `label`'s outer parentheses, split at top-level
/// commas, as byte ranges (a `...` is not an argument).
fn label_parameters(label: &str) -> Vec<Range<usize>> {
    match label.find('(') {
        Some(open) => label_parameters_from(label, open),
        None => vec![],
    }
}

/// As [`label_parameters`], for the parentheses that open at `open`: in a
/// built-in's signature, those after its name, not those of a
/// `tuple(...)` return type.
fn label_parameters_from(label: &str, open: usize) -> Vec<Range<usize>> {
    let mut close = label.len();
    let mut depth = 0;
    for (i, c) in label.char_indices().skip(open + 1) {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                close = i;
                break;
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    let mut out = vec![];
    let mut depth = 0;
    let mut start = open + 1;
    for (i, c) in label.char_indices().take(close).skip(open + 1) {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(start..close);
    out.into_iter()
        .map(|r| {
            let text = &label[r.clone()];
            let lead = text.len() - text.trim_start().len();
            r.start + lead..r.start + text.trim_end().len()
        })
        .filter(|r| !r.is_empty() && &label[r.clone()] != "...")
        .collect()
}

/// The signature of the combinator or kernel call around `offset` in a
/// `.lapsampler` kernel line.
pub fn signature_help(text: &str, offset: usize, index: &Index) -> Option<Signature> {
    if cursor::in_comment(text, offset) {
        return None;
    }
    let masked = cursor::mask_comments(text);
    let sections = cursor::sections(&masked, offset);
    if sections.len() == 2 && sections[1] == "init" {
        return optimize_signature(&masked, offset);
    }
    if sections.len() != 2 || sections[1] != "kernel" {
        return None;
    }
    let line = cursor::kernel_line_start(&masked, offset);
    let colon = cursor::line_colon(&masked, line, offset)?;
    let call = cursor::enclosing_call(&masked, colon + 1, offset)?;
    if let Some(c) = combinator(&call.callee.text) {
        let parameters: Vec<(Range<usize>, Option<String>)> = label_parameters(c.signature)
            .into_iter()
            .map(|r| (r, None))
            .collect();
        let active = call.arg.min(parameters.len().saturating_sub(1));
        return Some(Signature {
            label: c.signature.to_string(),
            documentation: Some(c.doc.to_string()),
            parameters,
            active: Some(active),
        });
    }
    let kernel = index.find(&call.callee)?;
    if kernel.error.is_some() {
        return None;
    }
    let mut label = format!("{}(", kernel.name);
    let mut parameters = vec![];
    for (i, s) in kernel.settings.iter().enumerate() {
        if i > 0 {
            label += ", ";
        }
        let start = label.len();
        label += &format!("{} = {}", s.name, s.default.as_deref().unwrap_or("..."));
        let mut doc = vec![];
        if let Some(a) = &s.adapt {
            doc.push(format!("`{a}`"));
        }
        if let Some(d) = &s.doc {
            doc.push(d.clone());
        }
        parameters.push((start..label.len(), (!doc.is_empty()).then(|| doc.join(" "))));
    }
    label += ")";
    // Settings are named: the active one is the one being written, else
    // the first not yet given.
    let arg = masked[call.arg_start..offset].trim_start();
    let typed: String = arg
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let given = cursor::named_args(&masked, call.open, offset);
    let active = if !typed.is_empty() {
        kernel
            .settings
            .iter()
            .position(|s| s.name == typed)
            .or_else(|| {
                (!arg.contains('='))
                    .then(|| {
                        kernel
                            .settings
                            .iter()
                            .position(|s| s.name.starts_with(&typed))
                    })
                    .flatten()
            })
    } else {
        kernel
            .settings
            .iter()
            .position(|s| !given.contains(&s.name))
    };
    Some(Signature {
        label,
        documentation: kernel.brief.clone(),
        parameters,
        active,
    })
}

/// The argument being written in a call of named arguments: the name
/// typed so far, else the first of `names` not yet given.
fn active_named(masked: &str, call: &cursor::Call, offset: usize, names: &[&str]) -> Option<usize> {
    let arg = masked[call.arg_start..offset].trim_start();
    let typed: String = arg.chars().take_while(|c| is_ident_char(*c)).collect();
    let given = cursor::named_args(masked, call.open, offset);
    if !typed.is_empty() {
        names.iter().position(|n| *n == typed).or_else(|| {
            (!arg.contains('='))
                .then(|| names.iter().position(|n| n.starts_with(&typed)))
                .flatten()
        })
    } else {
        names.iter().position(|n| !given.iter().any(|g| g == n))
    }
}

/// `optimize(...)` in `init { }` (extensions B1).
fn optimize_signature(masked: &str, offset: usize) -> Option<Signature> {
    let stmt_start = masked[..offset].rfind(['{', ';']).map_or(0, |i| i + 1);
    let call = cursor::enclosing_call(masked, stmt_start, offset)?;
    if call.callee.text != "optimize" {
        return None;
    }
    let o = optimize_item();
    let names: Vec<&str> = o.settings.iter().map(|(n, _)| *n).collect();
    let parameters = label_parameters(o.signature)
        .into_iter()
        .zip(o.settings)
        .map(|(r, (_, words))| {
            (
                r,
                (!words.is_empty()).then(|| {
                    format!(
                        "One of: {}.",
                        words
                            .iter()
                            .map(|w| format!("`{w}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }),
            )
        })
        .collect();
    Some(Signature {
        label: o.signature.to_string(),
        documentation: Some(o.doc.to_string()),
        parameters,
        active: active_named(masked, &call, offset, &names),
    })
}

/// Signature help in a Lapis file: the overloads of the function whose
/// call is open at `offset` (the file's own, its package's or an
/// import's, else a built-in, with the context functions where they are
/// defined), and which overload fits the arguments written so far.
pub fn kernel_signature_help(
    functions: &Functions,
    text: &str,
    offset: usize,
) -> Option<(Vec<Signature>, usize, usize)> {
    if cursor::in_comment(text, offset) {
        return None;
    }
    let masked = cursor::mask_comments(text);
    if in_string(&masked, offset) {
        return None;
    }
    let masked = crate::inlay::mask(text);
    let call = crate::inlay::open_call(&masked, offset)?;
    let name = call.callee.name;
    let own = functions.named(name);
    let labels: Vec<(String, Option<String>)> = if own.is_empty() {
        let b = builtin(name)
            .or_else(|| {
                in_population_kernel(&masked, offset)
                    .then(|| population_builtin(name))
                    .flatten()
            })
            .or_else(|| {
                in_batch_kernel(&masked, offset)
                    .then(|| batch_builtin(name))
                    .flatten()
            })?;
        if b.kind == BuiltinKind::Value {
            return None;
        }
        let doc = |_: &&str| Some(b.doc.to_string());
        b.signatures
            .iter()
            .map(|s| (s.to_string(), doc(s)))
            .collect()
    } else {
        own.into_iter().map(|f| (f.signature, f.doc)).collect()
    };
    Some(overloads(labels, call.arg))
}

/// `labels` (signature, documentation) as signature help for argument
/// `arg`: the first overload that takes as many is shown first.
fn overloads(labels: Vec<(String, Option<String>)>, arg: usize) -> (Vec<Signature>, usize, usize) {
    let signatures: Vec<Signature> = labels
        .into_iter()
        .map(|(label, documentation)| {
            let parameters: Vec<(Range<usize>, Option<String>)> =
                crate::inlay::parameter_ranges(&label)
                    .into_iter()
                    .map(|r| (r, None))
                    .collect();
            Signature {
                label,
                documentation,
                active: Some(arg.min(parameters.len().saturating_sub(1))),
                parameters,
            }
        })
        .collect();
    let first = signatures
        .iter()
        .position(|s| s.parameters.len() > arg)
        .unwrap_or(0);
    (signatures, first, arg)
}

/// Signature help on a target's density line: the function it names.
pub fn target_signature_help(
    functions: &Functions,
    text: &str,
    offset: usize,
) -> Option<(Vec<Signature>, usize, usize)> {
    if cursor::in_comment(text, offset) {
        return None;
    }
    let masked = crate::inlay::mask(text);
    let call = crate::inlay::open_call(&masked, offset)?;
    let found = functions.named(call.callee.name);
    let labels: Vec<_> = found.into_iter().map(|f| (f.signature, f.doc)).collect();
    (!labels.is_empty()).then(|| overloads(labels, call.arg))
}

// ---- go-to-definition --------------------------------------------------------

/// Where a kernel reference is defined.
#[derive(Clone, Debug, PartialEq)]
pub enum Definition {
    /// A `.lapis`, and the byte range of the kernel's name in it.
    File(PathBuf, Range<usize>),
    /// A built-in kernel, implemented in Rust (`BuiltIn::source()`).
    BuiltIn(BuiltIn),
    /// `sgld` or `sghmc`: a built-in written as a `.lapis`
    /// (`builtin_kernels::JAX_KERNELS`), opened as that source.
    JaxBuiltIn(&'static str),
}

/// The definition of the kernel named at `offset` in a `.lapsampler`.
pub fn definition(text: &str, offset: usize, index: &Index) -> Option<Definition> {
    if cursor::in_comment(text, offset) {
        return None;
    }
    let masked = cursor::mask_comments(text);
    let token = cursor::token_at(&masked, offset)?;
    let next = cursor::next_char(&masked, token.range.end);
    if token.kind == TokenKind::Name && (next == Some('=') || combinator(&token.text).is_some()) {
        return None;
    }
    let file = match index.find(&token) {
        Some(k) if k.origin == KernelOrigin::BuiltIn => {
            if let Some(name) = jax_kernel_name(&k.name) {
                return Some(Definition::JaxBuiltIn(name));
            }
            return BuiltIn::parse(&k.name).ok().map(Definition::BuiltIn);
        }
        Some(k) => k.file.clone()?,
        // A path outside the project is still a file.
        None if token.kind == TokenKind::Path => {
            let f = index.dir.join(&token.text);
            f.is_file().then_some(f)?
        }
        None => return None,
    };
    let source = std::fs::read_to_string(&file).unwrap_or_default();
    Some(Definition::File(file, kernel_name_range(&source)))
}

/// A built-in kernel's implementation as a file to open: written once
/// under `cache` (a directory per version of the source), read-only, as
/// `<name>.rs`. The source is the one built into this server
/// (`BuiltIn::source()`), so it matches the checker it was built with.
pub fn builtin_source_file(cache: &Path, b: BuiltIn) -> std::io::Result<PathBuf> {
    cached_source(cache, &format!("{}.rs", b.name()), b.source().1)
}

/// The name of a JAX built-in kernel (`sgld`, `sghmc`), as `'static`.
fn jax_kernel_name(name: &str) -> Option<&'static str> {
    laplace_sampler_syntax::builtin_kernels::JAX_KERNELS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(n, _)| *n)
}

/// A JAX built-in kernel's `.lapis` source as a file to open, written
/// as [`builtin_source_file`] writes a Rust one, with the range of the
/// kernel's name in it.
pub fn jax_builtin_source_file(
    cache: &Path,
    name: &str,
) -> std::io::Result<(PathBuf, Range<usize>)> {
    let (_, source) = laplace_sampler_syntax::builtin_kernels::JAX_KERNELS
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(|| std::io::Error::other(format!("no JAX built-in kernel {name}")))?;
    let file = cached_source(cache, &format!("{name}.lapis"), source)?;
    Ok((file, kernel_name_range(source)))
}

/// `source` as the read-only file `<cache>/<hash of source>/<file_name>`,
/// written only when it is not there already.
fn cached_source(cache: &Path, file_name: &str, source: &str) -> std::io::Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    let dir = cache.join(format!("{:016x}", h.finish()));
    let file = dir.join(file_name);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(source) {
        std::fs::create_dir_all(&dir)?;
        if file.exists() {
            let mut perms = std::fs::metadata(&file)?.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            std::fs::set_permissions(&file, perms)?;
        }
        std::fs::write(&file, source)?;
        let mut perms = std::fs::metadata(&file)?.permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms)?;
    }
    Ok(file)
}

/// The name in `kernel <name> {` (or the start of the file).
fn kernel_name_range(source: &str) -> Range<usize> {
    let masked = cursor::mask_comments(source);
    let b = masked.as_bytes();
    let mut from = 0;
    while let Some(i) = masked[from..].find("kernel").map(|i| from + i) {
        let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        let after = i + "kernel".len();
        if before_ok && b.get(after).is_some_and(|c| c.is_ascii_whitespace()) {
            let start = after + masked[after..].len() - masked[after..].trim_start().len();
            let end = masked[start..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(masked.len(), |e| start + e);
            return start..end;
        }
        from = after;
    }
    0..0
}

#[cfg(test)]
mod tests;
