use std::sync::Arc;
use std::time::Instant;

use tower_lsp_f::lsp_types::*;
use tower_lsp_f::Client;
use vn_modules::artifact::Toolchain;

use super::highlights::Highlights;
use crate::analysis::{AnalysisHandle, Analyzer, ReclaimMemory};
use crate::features::semantic_tokens::{build_semantic_tokens, Painted};

pub(crate) const SLOW_REQUEST_MS: u128 = 30;

pub struct Backend {
    pub client: Client,

    pub(crate) analysis: AnalysisHandle,

    pub(crate) std_error: Option<&'static str>,

    pub(crate) settings: super::settings::Settings,

    pub(crate) progress_supported: std::sync::atomic::AtomicBool,

    pub(crate) configuration_supported: std::sync::atomic::AtomicBool,

    pub(crate) token_refresh_supported: std::sync::atomic::AtomicBool,

    pub(crate) diagnostic_refresh_supported: std::sync::atomic::AtomicBool,

    pub(crate) highlights: Arc<Highlights>,
}

impl Backend {
    pub fn new(
        client: Client,
        toolchain: Toolchain,
        std_error: Option<&'static str>,
        reclaim: ReclaimMemory,
    ) -> Self {
        Self {
            client,
            analysis: AnalysisHandle::spawn(toolchain, reclaim),
            std_error,
            settings: super::settings::Settings::new(),
            progress_supported: std::sync::atomic::AtomicBool::new(false),
            configuration_supported: std::sync::atomic::AtomicBool::new(false),
            token_refresh_supported: std::sync::atomic::AtomicBool::new(false),
            diagnostic_refresh_supported: std::sync::atomic::AtomicBool::new(false),
            highlights: Arc::default(),
        }
    }

    pub(crate) async fn pull_configuration(&self) {
        if !self
            .configuration_supported
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let items = vec![ConfigurationItem {
            scope_uri: None,
            section: Some("vn".to_owned()),
        }];
        if let Ok(values) = self.client.configuration(items).await
            && let Some(value) = values.first()
        {
            self.settings.apply(value);
        }
    }

    pub(crate) async fn query<T, F>(&self, op: &str, f: F) -> Option<T>
    where
        F: FnOnce(&mut Analyzer) -> Option<T> + Send + 'static,
        T: Send + 'static,
    {
        let start = Instant::now();
        let result = self.analysis.run(f).await.flatten();
        self.log_slow(op, start.elapsed()).await;
        result
    }

    pub(crate) async fn painted(&self, op: &str, uri: String) -> Option<Arc<Painted>> {
        let two_phase = self
            .token_refresh_supported
            .load(std::sync::atomic::Ordering::Relaxed);
        if two_phase
            && let Some(text) = self.analysis.documents().text(&uri)
            && let Some(painted) = self.highlights.carried(&uri, &text)
        {
            return Some(painted);
        }
        let target = uri.clone();
        let painted = self
            .query(op, move |an| {
                let doc = if two_phase {
                    an.workspace.highlight(&target)
                } else {
                    an.workspace.current(&target)
                }?;
                Some(build_semantic_tokens(&doc))
            })
            .await?;
        Some(self.highlights.adopt(&uri, painted))
    }

    pub(crate) async fn log_slow(&self, op: &str, elapsed: std::time::Duration) {
        if !verbose() {
            return;
        }
        if elapsed.as_millis() >= SLOW_REQUEST_MS {
            self.client
                .log_message(
                    MessageType::Warning,
                    format!("[perf] {op} took {}ms", elapsed.as_millis()),
                )
                .await;
        }
    }
}

pub(crate) fn at(params: TextDocumentPositionParams) -> (String, Position) {
    (params.text_document.uri.to_string(), params.position)
}

pub(crate) fn verbose() -> bool {
    vn_core::env::process().lsp_debug
}
