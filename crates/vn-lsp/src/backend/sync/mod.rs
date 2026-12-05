pub mod edits;

use std::sync::Arc;
use std::time::Instant;

use tower_lsp_f::lsp_types::*;
use tower_lsp_f::Client;
use vn_sem::output::Interrupt;

use crate::analysis::AnalysisHandle;
use crate::backend::highlights::Highlights;
use crate::backend::Backend;
use crate::features::semantic_tokens::build_semantic_tokens;

const DEBOUNCE_MS: u64 = 150;

#[derive(Clone)]
struct Editor {
    client: Client,
    analysis: AnalysisHandle,
    highlights: Arc<Highlights>,
    refreshes_diagnostics: bool,
}

impl Editor {
    fn of(backend: &Backend) -> Self {
        Self {
            client: backend.client.clone(),
            analysis: backend.analysis.clone(),
            highlights: Arc::clone(&backend.highlights),
            refreshes_diagnostics: backend
                .diagnostic_refresh_supported
                .load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    async fn repaint(&self, uri: &str) -> Option<(usize, bool)> {
        let target = uri.to_owned();
        let (tokens, painted) = self
            .analysis
            .run(move |a| {
                let state = a.workspace.current(&target)?;
                Some((state.tokens.len(), build_semantic_tokens(&state)))
            })
            .await
            .flatten()?;
        let latest = self.analysis.documents().text(uri);
        let recolored = latest.is_some_and(|text| text == painted.source)
            && self.highlights.settle(uri, painted);
        Some((tokens, recolored))
    }

    async fn announce_outdated(&self, mut recolored: bool) {
        let outdated = self
            .analysis
            .run(|a| a.workspace.take_outdated())
            .await
            .unwrap_or_default();
        for uri in &outdated {
            if let Some((_, changed)) = self.repaint(uri).await {
                recolored |= changed;
            }
        }
        if recolored && let Err(error) = self.client.semantic_tokens_refresh().await {
            self.warn(format!("token refresh: {error}")).await;
        }
        if !outdated.is_empty()
            && self.refreshes_diagnostics
            && let Err(error) = self.client.workspace_diagnostic_refresh().await
        {
            self.warn(format!("diagnostic refresh: {error}")).await;
        }
    }

    async fn warn(&self, message: String) {
        self.client.log_message(MessageType::Warning, message).await;
    }

    async fn analyze(&self, uri: &str) {
        let start = Instant::now();
        let Some((tokens, recolored)) = self.repaint(uri).await else {
            return;
        };
        self.announce_outdated(recolored).await;

        if super::state::verbose() {
            let file_name = uri.rsplit(['/', '\\']).next().unwrap_or(uri);
            self.client
                .log_message(
                    MessageType::Log,
                    format!(
                        "── {file_name}  ({tokens} tokens) [{}ms]",
                        start.elapsed().as_millis(),
                    ),
                )
                .await;
        }
    }
}

fn announce_later(backend: &Backend) {
    let editor = Editor::of(backend);
    tokio::spawn(async move { editor.announce_outdated(false).await });
}

fn analyze_after_pause(backend: &Backend, uri: String, token: Interrupt) {
    let target = uri.clone();
    backend
        .analysis
        .submit(move |a| a.workspace.invalidate(&target));
    let editor = Editor::of(backend);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS)).await;
        if !token.is_requested() {
            editor.analyze(&uri).await;
        }
    });
}

fn open(backend: &Backend, uri: String, source: &str) {
    let token = backend.analysis.documents().open(&uri, source);
    analyze_after_pause(backend, uri, token);
}

async fn reindex_from_disk(backend: &Backend, uri: Uri) {
    let Ok(path) = uri.to_file_path() else {
        return;
    };
    let Ok(Ok(source)) = tokio::task::spawn_blocking(move || std::fs::read_to_string(path)).await
    else {
        return;
    };
    backend
        .analysis
        .submit(move |a| a.workspace.reload_file(uri.to_string(), source));
}

pub async fn did_open(backend: &Backend, params: DidOpenTextDocumentParams) {
    open(
        backend,
        params.text_document.uri.to_string(),
        &params.text_document.text,
    );
}

pub async fn did_change(backend: &Backend, params: DidChangeTextDocumentParams) {
    let uri = params
        .text_document
        .text_document_identifier
        .uri
        .to_string();
    let changes = params.content_changes;
    let token = backend
        .analysis
        .documents()
        .edit(&uri, |source| edits::apply_changes(source, changes));
    if let Some(token) = token {
        analyze_after_pause(backend, uri, token);
    }
}

pub async fn did_save(backend: &Backend, params: DidSaveTextDocumentParams) {
    if let Some(text) = params.text {
        open(backend, params.text_document.uri.to_string(), &text);
    }
}

pub async fn did_close(backend: &Backend, params: DidCloseTextDocumentParams) {
    let uri = params.text_document.uri.to_string();
    backend.highlights.forget(&uri);
    backend.analysis.documents().close(&uri);
    backend
        .analysis
        .submit(move |a| a.workspace.close_file(&uri));
    announce_later(backend);
}

pub async fn did_change_watched_files(backend: &Backend, params: DidChangeWatchedFilesParams) {
    for event in params.changes {
        if event.kind == FileChangeType::Deleted {
            let uri = event.uri.to_string();
            backend
                .analysis
                .submit(move |a| a.workspace.remove_file(&uri));
            continue;
        }
        reindex_from_disk(backend, event.uri).await;
    }
    announce_later(backend);
}

pub async fn did_create_files(backend: &Backend, params: CreateFilesParams) {
    for file in params.files {
        if let Ok(uri) = Uri::parse(&file.uri) {
            reindex_from_disk(backend, uri).await;
        }
    }
    announce_later(backend);
}

pub async fn did_delete_files(backend: &Backend, params: DeleteFilesParams) {
    for file in params.files {
        let uri_str = file.uri.clone();
        backend
            .analysis
            .submit(move |a| a.workspace.remove_file(&uri_str));
    }
    announce_later(backend);
}

pub async fn did_rename_files(backend: &Backend, params: RenameFilesParams) {
    for file in params.files {
        let old_str = file.old_uri.clone();
        let Ok(new_uri) = Uri::parse(&file.new_uri) else {
            continue;
        };
        backend
            .analysis
            .submit(move |a| a.workspace.remove_file(&old_str));
        reindex_from_disk(backend, new_uri).await;
    }
    announce_later(backend);
}

pub async fn will_rename_files(
    backend: &Backend,
    params: RenameFilesParams,
) -> tower_lsp_f::jsonrpc::Result<Option<WorkspaceEdit>> {
    let renames: Vec<(String, String)> = params
        .files
        .iter()
        .map(|f| (f.old_uri.clone(), f.new_uri.clone()))
        .collect();
    Ok(backend
        .query("will_rename", move |an| {
            crate::features::file_operations::rename_edits(&an.workspace, &renames)
        })
        .await)
}
