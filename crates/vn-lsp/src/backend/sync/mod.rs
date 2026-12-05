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

fn analyze_after_pause(backend: &Backend, uri: String, token: Interrupt) {
    let client = backend.client.clone();
    let analysis = backend.analysis.clone();
    let highlights = Arc::clone(&backend.highlights);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS)).await;
        if !token.is_requested() {
            analyze(client, analysis, highlights, uri).await;
        }
    });
}

async fn analyze(
    client: Client,
    analysis: AnalysisHandle,
    highlights: Arc<Highlights>,
    uri: String,
) {
    let start = Instant::now();
    let file_name = uri.rsplit(['/', '\\']).next().unwrap_or(&uri).to_owned();
    let target = uri.clone();
    let painted = analysis
        .run(move |a| {
            let state = a.workspace.current(&target)?;
            Some((state.tokens.len(), build_semantic_tokens(&state)))
        })
        .await
        .flatten();
    let Some((tokens, painted)) = painted else {
        return;
    };
    let latest = analysis.documents().text(&uri);
    if latest.is_some_and(|text| text == painted.source)
        && highlights.settle(&uri, painted)
        && let Err(error) = client.semantic_tokens_refresh().await
    {
        client
            .log_message(MessageType::Warning, format!("token refresh: {error}"))
            .await;
    }

    if super::state::verbose() {
        client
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
        .submit(move |a| a.workspace.index_file(uri.to_string(), source));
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
}

pub async fn did_create_files(backend: &Backend, params: CreateFilesParams) {
    for file in params.files {
        if let Ok(uri) = Uri::parse(&file.uri) {
            reindex_from_disk(backend, uri).await;
        }
    }
}

pub async fn did_delete_files(backend: &Backend, params: DeleteFilesParams) {
    for file in params.files {
        let uri_str = file.uri.clone();
        backend
            .analysis
            .submit(move |a| a.workspace.remove_file(&uri_str));
    }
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
