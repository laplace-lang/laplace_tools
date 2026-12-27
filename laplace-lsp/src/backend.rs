//! The `tower-lsp` `LanguageServer` implementation: document store,
//! debounced diagnostics, semantic tokens, completion, hover, and
//! go-to-definition, all built on top of `analysis`/`diagnostics`/
//! `completion`/`functions`/`workspace`. `.lapis` and `.lapsampler`
//! documents go to `sampler`.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use dashmap::DashMap;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{async_trait, Client, LanguageServer};

use crate::analysis::{self, TOKEN_TYPES};
use crate::completion;
use crate::diagnostics;
use crate::dialect::Dialect;
use crate::functions;
use crate::hover;
use crate::inlay;
use crate::position;
use crate::sampler::{self, features, functions::Functions, model, Language};
use crate::stanc;
use crate::testfile;
use crate::workspace;

/// How long to wait after the last edit before running diagnostics, so a
/// fast typist doesn't trigger a full codegen pass per keystroke.
const DIAGNOSTICS_DEBOUNCE: Duration = Duration::from_millis(350);

/// The same for `.lapis`/`.lapsampler`: their check is a parse and a
/// type check in process, with no codegen and no `stanc`, so it can run
/// sooner.
const SAMPLER_DIAGNOSTICS_DEBOUNCE: Duration = Duration::from_millis(200);

pub struct Backend {
    client: Client,
    documents: Arc<DashMap<Url, String>>,
    generations: Arc<DashMap<Url, Arc<AtomicU64>>>,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Backend {
            client,
            documents: Arc::new(DashMap::new()),
            generations: Arc::new(DashMap::new()),
        }
    }

    fn schedule_diagnostics(&self, uri: Url) {
        let generation = self
            .generations
            .entry(uri.clone())
            .or_insert_with(|| Arc::new(AtomicU64::new(0)))
            .clone();
        let my_generation = generation.fetch_add(1, Ordering::SeqCst) + 1;

        let client = self.client.clone();
        let documents = self.documents.clone();

        if let Some(language) = Language::for_uri(&uri) {
            tokio::spawn(async move {
                tokio::time::sleep(SAMPLER_DIAGNOSTICS_DEBOUNCE).await;
                if generation.load(Ordering::SeqCst) != my_generation {
                    return;
                }
                let Some(text) = documents.get(&uri).map(|entry| entry.clone()) else {
                    return;
                };
                let Ok(path) = uri.to_file_path() else {
                    return;
                };
                // Reads kernel files and laplace.lock from disk.
                let Ok(diags) = tokio::task::spawn_blocking(move || {
                    sampler::diagnostics(language, &path, &text)
                })
                .await
                else {
                    return;
                };
                if generation.load(Ordering::SeqCst) != my_generation {
                    return;
                }
                client.publish_diagnostics(uri, diags, None).await;
            });
            return;
        }

        if testfile::is_test_file(&uri) {
            tokio::spawn(async move {
                tokio::time::sleep(DIAGNOSTICS_DEBOUNCE).await;
                if generation.load(Ordering::SeqCst) != my_generation {
                    return;
                }
                let Some(text) = documents.get(&uri).map(|entry| entry.clone()) else {
                    return;
                };
                let Ok(path) = uri.to_file_path() else {
                    return;
                };
                // Loads the package and its dependencies from disk and may
                // run stanc, so off the async executor.
                let Ok(diags) = tokio::task::spawn_blocking(move || {
                    let cache_root = workspace::default_cache_root();
                    testfile::diagnostics(&path, &text, &cache_root, stanc::stanc_path())
                })
                .await
                else {
                    return;
                };
                if generation.load(Ordering::SeqCst) != my_generation {
                    return;
                }
                client.publish_diagnostics(uri, diags, None).await;
            });
            return;
        }

        tokio::spawn(async move {
            tokio::time::sleep(DIAGNOSTICS_DEBOUNCE).await;
            if generation.load(Ordering::SeqCst) != my_generation {
                return; // superseded by a newer edit
            }
            let Some(text) = documents.get(&uri).map(|entry| entry.clone()) else {
                return;
            };
            let mut diags = diagnostics::compute_diagnostics_for_uri(&uri, &text);

            // Best-effort live `stanc` type-checking (catches missing
            // semicolons, unknown types, incompatible operand types, ...) on
            // top of the always-on import/lockfile checks above. Shells out
            // to a subprocess, so it runs off the async executor; silently
            // contributes nothing if `stanc` isn't installed.
            let stanc_uri = uri.clone();
            let stanc_text = text.clone();
            if let Ok(stanc_diags) = tokio::task::spawn_blocking(move || {
                stanc::compute_stanc_diagnostics_for_uri(&stanc_uri, &stanc_text)
            })
            .await
            {
                diags.extend(stanc_diags);
            }

            if generation.load(Ordering::SeqCst) != my_generation {
                return; // superseded while the stanc pass was running
            }
            client.publish_diagnostics(uri, diags, None).await;
        });
    }
}

#[async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                completion_provider: Some(CompletionOptions {
                    // `:` for `pkg::`. The rest are for sampler files only
                    // (a setting after `(` or `,`, a path after `/`); a
                    // .laplace request they trigger answers nothing.
                    trigger_characters: Some([":", "(", ",", "/", "\""].map(String::from).to_vec()),
                    resolve_provider: Some(false),
                    ..Default::default()
                }),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(["(", ",", "|"].map(String::from).to_vec()),
                    retrigger_characters: None,
                    work_done_progress_options: Default::default(),
                }),
                definition_provider: Some(OneOf::Left(true)),
                // Parameter names before arguments, in every language.
                inlay_hint_provider: Some(OneOf::Left(true)),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            legend: SemanticTokensLegend {
                                token_types: TOKEN_TYPES
                                    .iter()
                                    .map(|s| SemanticTokenType::new(s))
                                    .collect(),
                                token_modifiers: vec![],
                            },
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                            range: Some(false),
                            work_done_progress_options: Default::default(),
                        },
                    ),
                ),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "laplace-lsp".to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "laplace-lsp initialized")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri;
        self.documents
            .insert(uri.clone(), params.text_document.text);
        self.schedule_diagnostics(uri);
    }

    async fn did_change(&self, mut params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        if let Some(change) = params.content_changes.pop() {
            self.documents.insert(uri.clone(), change.text);
        }
        self.schedule_diagnostics(uri);
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri;
        // An open .lapsampler reads the kernels it names from disk, so
        // saving a kernel re-checks every open sampler file, and drops the
        // cached kernel indexes (its tuning values or docs may have
        // changed, or it is new).
        if Language::for_uri(&uri) == Some(Language::Kernel) {
            index_cache().clear();
            let samplers: Vec<Url> = self
                .documents
                .iter()
                .map(|entry| entry.key().clone())
                .filter(|u| *u != uri && Language::for_uri(u) == Some(Language::Sampler))
                .collect();
            for sampler_uri in samplers {
                self.schedule_diagnostics(sampler_uri);
            }
        }
        if self.documents.contains_key(&uri) {
            self.schedule_diagnostics(uri);
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.documents.remove(&uri);
        self.generations.remove(&uri);
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        if let Some(language) = Language::for_uri(&uri) {
            let items = sampler_completion(&uri, language, text, position).await;
            return Ok(Some(CompletionResponse::Array(items)));
        }
        let sampler_trigger = params
            .context
            .and_then(|c| c.trigger_character)
            .is_some_and(|c| c != ":");
        if sampler_trigger {
            return Ok(None);
        }

        let offset = position::position_to_offset(&text, position);
        let prefix = &text[..offset.min(text.len())];

        if let Some(package) = package_prefix(prefix) {
            let Ok(path) = uri.to_file_path() else {
                return Ok(None);
            };
            if testfile::is_test_path(&path) {
                if let Some(items) = testfile::own_package_completions(&path, &package) {
                    return Ok(Some(CompletionResponse::Array(items)));
                }
            }
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let cache_root = workspace::default_cache_root();
            let lockfile = workspace::find_lockfile(dir);
            let lock = lockfile
                .as_ref()
                .and_then(|p| laplace::resolve::lockfile::read_lockfile(p).ok())
                .unwrap_or_default();
            let items =
                completion::package_completions(&lock, lockfile.as_deref(), &cache_root, &package);
            return Ok(Some(CompletionResponse::Array(items)));
        }

        if testfile::is_test_file(&uri) {
            let Ok(path) = uri.to_file_path() else {
                return Ok(None);
            };
            let mut items = testfile::general_completions(&path, &text);
            // Variables the test declares; no block keywords, which a test
            // file has none of.
            let analysis = analysis::analyze(&text);
            items.extend(
                completion::general_completions(&analysis, Dialect::Library)
                    .into_iter()
                    .filter(|i| i.kind == Some(CompletionItemKind::VARIABLE)),
            );
            return Ok(Some(CompletionResponse::Array(items)));
        }

        let analysis = analysis::analyze(&text);
        Ok(Some(CompletionResponse::Array(
            completion::general_completions(&analysis, Dialect::for_uri(&uri)),
        )))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        if let Some(language) = Language::for_uri(&uri) {
            return Ok(sampler_hover(&uri, language, text, position).await);
        }

        let offset = position::position_to_offset(&text, position);
        let test_path = uri
            .to_file_path()
            .ok()
            .filter(|p| testfile::is_test_path(p));
        if test_path.is_some() {
            if let Some(md) = testfile::assertion_hover(&text, offset) {
                return Ok(Some(markdown_hover(md)));
            }
        }
        let analysis = analysis::analyze(&text);
        let Some(call) = analysis
            .library_calls
            .iter()
            .find(|c| c.range.contains(&offset))
        else {
            let path = uri.to_file_path().ok();
            return Ok(functions::own_hover(path.as_deref(), &text, offset).map(
                |(range, value)| Hover {
                    range: Some(lsp_range(&text, range)),
                    ..markdown_hover(value)
                },
            ));
        };
        if let Some(path) = &test_path {
            if let Some(rendered) = testfile::own_package_hover(path, &call.package, &call.func) {
                return Ok(Some(markdown_hover(hover::markdown(&rendered))));
            }
        }

        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        let Some(lockfile_path) = workspace::find_lockfile(dir) else {
            return Ok(None);
        };
        let cache_root = workspace::default_cache_root();

        match laplace::docs::lookup(&lockfile_path, &cache_root, &call.package, &call.func) {
            Ok(sigs) => Ok(Some(Hover {
                contents: HoverContents::Markup(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: hover::markdown(&laplace::docs::render_overloads(&call.package, &sigs)),
                }),
                range: None,
            })),
            Err(_) => Ok(None),
        }
    }

    async fn signature_help(&self, params: SignatureHelpParams) -> Result<Option<SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        let index = match Language::for_uri(&uri) {
            Some(Language::Sampler) => sampler_index(&uri, Language::Sampler).await,
            _ => None,
        };
        // Reads the package's files.
        Ok(tokio::task::spawn_blocking(move || {
            let offset = position::position_to_offset(&text, position);
            let path = uri.to_file_path().ok();
            let found = match Language::for_uri(&uri) {
                None => functions::signature_help(path.as_deref(), &text, offset),
                Some(Language::Kernel) => {
                    let f = Functions::new(Language::Kernel, path.as_deref()?, &text);
                    features::kernel_signature_help(&f, &text, offset)
                }
                Some(Language::Sampler) => {
                    if let Some(sig) = features::signature_help(&text, offset, index.as_deref()?) {
                        let active = sig.active;
                        return Some(signature_help_of(vec![sig], 0, active));
                    }
                    let f = Functions::new(Language::Sampler, path.as_deref()?, &text);
                    features::target_signature_help(&f, &text, offset)
                }
            };
            found.map(|(sigs, active, arg)| signature_help_of(sigs, active, Some(arg)))
        })
        .await
        .ok()
        .flatten())
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        if let Some(language) = Language::for_uri(&uri) {
            return Ok(sampler_definition(&uri, language, text, position)
                .await
                .map(GotoDefinitionResponse::Scalar));
        }

        let offset = position::position_to_offset(&text, position);
        let analysis = analysis::analyze(&text);
        let Some(call) = analysis
            .library_calls
            .iter()
            .find(|c| c.range.contains(&offset))
        else {
            let path = uri.to_file_path().ok();
            return Ok(functions::own_definition(path.as_deref(), &text, offset)
                .and_then(|found| function_location(&uri, found))
                .map(GotoDefinitionResponse::Scalar));
        };

        let Ok(path) = uri.to_file_path() else {
            return Ok(None);
        };
        // A test's own package is its source directory, not a cache entry.
        let package_dir = match testfile::is_test_path(&path)
            .then(|| testfile::own_package_dir(&path, &call.package))
            .flatten()
        {
            Some(dir) => dir,
            None => {
                let dir = path.parent().unwrap_or_else(|| Path::new("."));
                let Some(lockfile_path) = workspace::find_lockfile(dir) else {
                    return Ok(None);
                };
                let Ok(lock) = laplace::resolve::lockfile::read_lockfile(&lockfile_path) else {
                    return Ok(None);
                };
                let Some(locked) = lock.packages.iter().find(|p| p.name == call.package) else {
                    return Ok(None);
                };
                // A path dependency's own files, the ones to edit, not the
                // copy a build reads.
                let own = laplace::resolve::path::parse_path_source(&locked.source)
                    .and_then(|relative| Some(lockfile_path.parent()?.join(relative)))
                    .and_then(|dir| dir.canonicalize().ok());
                let Some(dir) = own.or_else(|| {
                    let cache_root = workspace::default_cache_root();
                    workspace::package_dir(Some(&lockfile_path), &cache_root, locked)
                }) else {
                    return Ok(None);
                };
                dir
            }
        };

        let Some((file, def_offset)) =
            workspace::find_function_definition(&package_dir, &call.func)
        else {
            return Ok(None);
        };
        let Ok(def_source) = std::fs::read_to_string(&file) else {
            return Ok(None);
        };
        let Ok(def_uri) = Url::from_file_path(&file) else {
            return Ok(None);
        };
        let starts = position::line_starts(&def_source);
        let start_pos = position::offset_to_position(&def_source, &starts, def_offset);
        let end_pos = position::offset_to_position(
            &def_source,
            &starts,
            (def_offset + call.func.len()).min(def_source.len()),
        );

        Ok(Some(GotoDefinitionResponse::Scalar(Location {
            uri: def_uri,
            range: Range {
                start: start_pos,
                end: end_pos,
            },
        })))
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> Result<Option<Vec<InlayHint>>> {
        let uri = params.text_document.uri;
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        let language = Language::for_uri(&uri);
        let path = uri.to_file_path().ok();
        let range = params.range;
        let hints = tokio::task::spawn_blocking(move || {
            let within = position::position_to_offset(&text, range.start)
                ..position::position_to_offset(&text, range.end);
            let found = match (language, &path) {
                (Some(language), Some(p)) => {
                    let functions = Functions::new(language, p, &text);
                    match language {
                        Language::Kernel => inlay::kernel_hints(&functions, &text, within),
                        Language::Sampler => inlay::sampler_hints(&functions, &text, within),
                    }
                }
                (Some(_), None) => vec![],
                (None, _) => inlay::laplace_hints(path.as_deref(), &text, within),
            };
            let starts = position::line_starts(&text);
            found
                .into_iter()
                .map(|h| InlayHint {
                    position: position::offset_to_position(&text, &starts, h.offset),
                    label: InlayHintLabel::String(h.label),
                    kind: Some(InlayHintKind::PARAMETER),
                    text_edits: None,
                    tooltip: None,
                    padding_left: None,
                    padding_right: Some(true),
                    // The extension's `laplace.inlayHints.parameterNames =
                    // "literals"` keeps only these.
                    data: Some(serde_json::json!({ "literal": h.literal })),
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        Ok(Some(hints))
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        let uri = params.text_document.uri;
        if Language::for_uri(&uri).is_some() {
            return Ok(None);
        }
        let Some(text) = self.documents.get(&uri).map(|entry| entry.clone()) else {
            return Ok(None);
        };
        let analysis = analysis::analyze(&text);
        let raw = analysis::collect_tokens(&text, &analysis);
        let data = position::build_semantic_tokens(&text, &raw);
        Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
            result_id: None,
            data,
        })))
    }
}

/// A function's definition, in the document `uri` or another file.
fn function_location(
    uri: &Url,
    (file, source, range): (Option<std::path::PathBuf>, String, std::ops::Range<usize>),
) -> Option<Location> {
    Some(Location {
        uri: match file {
            Some(file) => Url::from_file_path(file).ok()?,
            None => uri.clone(),
        },
        range: lsp_range(&source, range),
    })
}

fn markdown_hover(value: String) -> Hover {
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: None,
    }
}

/// If `prefix` (all text up to the cursor) ends with `<ident>::<partial>`,
/// return `<ident>` -- the package name completion should be scoped to.
fn package_prefix(prefix: &str) -> Option<String> {
    let (before, after) = prefix.rsplit_once("::")?;
    if !after.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let name: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// How long a kernel index is reused. Building one scans the project for
/// `.lapis` files: milliseconds in a project, but up to a second for a
/// sampler with no laplace.lock in a large directory (Q9), and completion
/// asks on every keystroke.
const INDEX_TTL: Duration = Duration::from_secs(10);

type IndexCache = DashMap<std::path::PathBuf, (std::time::Instant, Arc<features::Index>)>;

/// Kernel indexes by sampler directory. Cleared when a `.lapis` is
/// saved, so a new or edited kernel shows at once.
fn index_cache() -> &'static IndexCache {
    static CACHE: std::sync::OnceLock<IndexCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

/// The kernel index for a `.lapsampler` (read from disk off the async
/// executor, then reused for [`INDEX_TTL`]). `None` for a `.lapis`,
/// which needs none.
async fn sampler_index(uri: &Url, language: Language) -> Option<Arc<features::Index>> {
    if language != Language::Sampler {
        return None;
    }
    let path = uri.to_file_path().ok()?;
    let dir = path.parent()?.to_path_buf();
    if let Some(entry) = index_cache().get(&dir) {
        if entry.0.elapsed() < INDEX_TTL {
            return Some(entry.1.clone());
        }
    }
    let index = tokio::task::spawn_blocking(move || features::Index::for_document(&path))
        .await
        .ok()?;
    let index = Arc::new(index);
    index_cache().insert(dir, (std::time::Instant::now(), index.clone()));
    Some(index)
}

/// A byte range of `text` as an LSP range.
fn lsp_range(text: &str, range: std::ops::Range<usize>) -> Range {
    let starts = position::line_starts(text);
    Range {
        start: position::offset_to_position(text, &starts, range.start),
        end: position::offset_to_position(text, &starts, range.end),
    }
}

async fn sampler_hover(
    uri: &Url,
    language: Language,
    text: String,
    position: Position,
) -> Option<Hover> {
    let offset = position::position_to_offset(&text, position);
    let index = sampler_index(uri, language).await;
    let path = uri.to_file_path().ok()?;
    let functions = Functions::new(language, &path, &text);
    let (range, markdown) = sampler::functions::hover(&functions, offset)
        .or_else(|| features::hover(language, &text, offset, index.as_deref()))?;
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: markdown,
        }),
        range: Some(lsp_range(&text, range)),
    })
}

async fn sampler_completion(
    uri: &Url,
    language: Language,
    text: String,
    position: Position,
) -> Vec<CompletionItem> {
    let offset = position::position_to_offset(&text, position);
    let index = sampler_index(uri, language).await;
    // The model, for parameter names in block(...): one small file read.
    let model = match (language, uri.to_file_path()) {
        (Language::Sampler, Ok(path)) => {
            let text = text.clone();
            tokio::task::spawn_blocking(move || model::load(&path, &text))
                .await
                .ok()
                .flatten()
        }
        _ => None,
    };
    // After `source::`, that source's functions: in a Lapis file, and on a
    // target's density lines.
    let functions = uri.to_file_path().ok().and_then(|path| {
        let in_kernel_line = language == Language::Sampler
            && sampler::cursor::sections(&sampler::cursor::mask_comments(&text), offset)
                .get(1)
                .is_none_or(|s| s != "target");
        if in_kernel_line || sampler::cursor::in_comment(&text, offset) {
            return None;
        }
        sampler::functions::completions(&Functions::new(language, &path, &text), offset)
    });
    functions
        .unwrap_or_else(|| {
            features::completion(language, &text, offset, index.as_deref(), model.as_ref())
        })
        .into_iter()
        .map(|item| CompletionItem {
            label: item.label.clone(),
            kind: Some(match item.kind {
                features::ItemKind::Value => CompletionItemKind::VARIABLE,
                features::ItemKind::Function => CompletionItemKind::FUNCTION,
                features::ItemKind::Keyword => CompletionItemKind::KEYWORD,
                features::ItemKind::Setting => CompletionItemKind::PROPERTY,
                features::ItemKind::Parameter => CompletionItemKind::FIELD,
            }),
            detail: item.detail,
            documentation: item.documentation.map(|value| {
                Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value,
                })
            }),
            sort_text: Some(item.sort),
            filter_text: Some(item.label),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range: lsp_range(&text, item.replace),
                new_text: item.insert,
            })),
            ..Default::default()
        })
        .collect()
}

/// Where built-in kernels' sources are written for go-to-definition:
/// `$XDG_CACHE_HOME/laplace-lsp/builtin-kernels`, else under `~/.cache`.
fn builtin_kernels_cache() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    Some(base.join("laplace-lsp").join("builtin-kernels"))
}

async fn sampler_definition(
    uri: &Url,
    language: Language,
    text: String,
    position: Position,
) -> Option<Location> {
    let offset = position::position_to_offset(&text, position);
    let path = uri.to_file_path().ok()?;
    let found = sampler::functions::definition(&Functions::new(language, &path, &text), offset);
    if let Some(found) = found {
        return function_location(uri, found);
    }
    let index = sampler_index(uri, language).await?;
    tokio::task::spawn_blocking(move || {
        let (file, range) = match features::definition(&text, offset, &index)? {
            features::Definition::File(file, range) => (file, range),
            features::Definition::BuiltIn(b) => {
                let file = features::builtin_source_file(&builtin_kernels_cache()?, b).ok()?;
                (file, 0..0)
            }
            features::Definition::JaxBuiltIn(name) => {
                features::jax_builtin_source_file(&builtin_kernels_cache()?, name).ok()?
            }
        };
        let source = std::fs::read_to_string(&file).ok()?;
        Some(Location {
            uri: Url::from_file_path(&file).ok()?,
            range: lsp_range(&source, range),
        })
    })
    .await
    .ok()
    .flatten()
}

/// LSP signature help for `signatures`, `active` being the one shown first.
fn signature_help_of(
    signatures: Vec<features::Signature>,
    active: usize,
    active_parameter: Option<usize>,
) -> SignatureHelp {
    let information = signatures
        .into_iter()
        .map(|sig| {
            // Parameter labels are [start, end) offsets into the label, in
            // UTF-16 code units.
            let utf16 = |byte: usize| sig.label[..byte].encode_utf16().count() as u32;
            let parameters = sig
                .parameters
                .iter()
                .map(|(range, doc)| ParameterInformation {
                    label: ParameterLabel::LabelOffsets([utf16(range.start), utf16(range.end)]),
                    documentation: doc.clone().map(|value| {
                        Documentation::MarkupContent(MarkupContent {
                            kind: MarkupKind::Markdown,
                            value,
                        })
                    }),
                })
                .collect();
            SignatureInformation {
                label: sig.label.clone(),
                documentation: sig.documentation.map(|value| {
                    Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value,
                    })
                }),
                parameters: Some(parameters),
                active_parameter: sig.active.map(|a| a as u32),
            }
        })
        .collect();
    SignatureHelp {
        signatures: information,
        active_signature: Some(active as u32),
        active_parameter: active_parameter.map(|a| a as u32),
    }
}
