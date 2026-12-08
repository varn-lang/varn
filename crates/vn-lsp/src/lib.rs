pub mod analysis;
pub mod backend;
pub mod constants;
pub mod db;
pub mod document;
pub mod features;
pub mod index;
pub mod pipeline;
pub mod query;
pub mod util;
pub mod workspace;

use vn_modules::library::Distribution;

#[tokio::main]
pub async fn run_server(distribution: Distribution, reclaim: analysis::ReclaimMemory) {
    workspace::std_sources::materialize(&distribution.library);

    eprintln!("Varn LSP server listening on stdio (JSON-RPC). Connect your editor or press Ctrl+C to exit.");

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();
    let (service, socket) = tower_lsp_f::LspService::new(|client| {
        backend::Backend::new(client, distribution.clone(), reclaim)
    });
    tower_lsp_f::Server::new(stdin, stdout, socket)
        .serve(service)
        .await;
}

#[tokio::main]
pub async fn run_server_tcp(
    distribution: Distribution,
    addr: &str,
    reclaim: analysis::ReclaimMemory,
) {
    workspace::std_sources::materialize(&distribution.library);

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Failed to bind TCP listener on {addr}: {e}");
            return;
        }
    };

    eprintln!("Varn LSP server listening on TCP {addr}. Press Ctrl+C to exit.");

    while let Ok((stream, client_addr)) = listener.accept().await {
        eprintln!("LSP client connected from {client_addr}");
        let (read, write) = stream.into_split();
        let (service, socket) = tower_lsp_f::LspService::new(|client| {
            backend::Backend::new(client, distribution.clone(), reclaim)
        });
        let service = tower_lsp_f::Server::new(read, write, socket).serve(service);
        tokio::spawn(async move {
            service.await;
            eprintln!("LSP client disconnected: {client_addr}");
        });
    }
}
