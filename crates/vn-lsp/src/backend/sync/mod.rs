pub mod edits;

use std::time::Instant;

use tower_lsp_f::lsp_types::*;
use tower_lsp_f::Client;
use vn_sem::output::Interrupt;

use crate::analysis::AnalysisHandle;
use crate::backend::Backend;

const DEBOUNCE_MS: u64 = 150;

fn analyze_after_pause(backend: &Backend, uri: String, token: Interrupt) {
    let client = backend.client.clone();
    let analysis = backend.analysis.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(DEBOUNCE_MS)).await;
        if !token.is_requested() {
            analyze(client, analysis, uri).await;
        }
    });
}

async fn analyze(client: Client, analysis: AnalysisHandle, uri: String) {
    let start = Instant::now();
    let file_name = uri.rsplit(['/', '\\']).next().unwrap_or(&uri).to_owned();
    let outcome = analysis
        .run(move |a| {
            let tokens = a.workspace.current(&uri).map(|state| state.tokens.len());
            (tokens, a.workspace.take_provisional(&uri))
        })
        .await;
    let Some((tokens, outlined)) = outcome else {
        return;
    };
    if outlined && let Err(error) = client.semantic_tokens_refresh().await {
        client
            .log_message(MessageType::Warning, format!("token refresh: {error}"))
            .await;
    }

    if let Some(tokens) = tokens
        && super::state::verbose()
    {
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

async fn open(backend: &Backend, uri: String, source: String) {
    let opened = uri.clone();
    let token = backend
        .analysis
        .run(move |a| a.workspace.open_file(&opened, &source))
        .await;
    if let Some(token) = token {
        analyze_after_pause(backend, uri, token);
    }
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
        params.text_document.text,
    )
    .await;
}

pub async fn did_change(backend: &Backend, params: DidChangeTextDocumentParams) {
    let uri = params
        .text_document
        .text_document_identifier
        .uri
        .to_string();
    let changes = params.content_changes;
    backend.analysis.supersede(&uri);
    let edited = uri.clone();
    let token = backend
        .analysis
        .run(move |a| {
            a.workspace
                .edit_file(&edited, |source| edits::apply_changes(source, changes))
        })
        .await
        .flatten();

    if let Some(token) = token {
        analyze_after_pause(backend, uri, token);
    }
}

pub async fn did_save(backend: &Backend, params: DidSaveTextDocumentParams) {
    if let Some(text) = params.text {
        open(backend, params.text_document.uri.to_string(), text).await;
    }
}

pub async fn did_close(backend: &Backend, params: DidCloseTextDocumentParams) {
    let uri = params.text_document.uri.to_string();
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
