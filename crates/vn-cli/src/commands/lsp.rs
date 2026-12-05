use crate::cli::LspArgs;
use crate::error::CliError;

fn reclaim_memory() {
    unsafe { libmimalloc_sys::mi_collect(true) }
}

pub fn execute(args: LspArgs) -> Result<(), CliError> {
    if let Some(port) = args.port {
        vn_lsp::run_server_tcp(&format!("127.0.0.1:{port}"), reclaim_memory);
    } else if let Some(tcp) = args.tcp {
        vn_lsp::run_server_tcp(&tcp, reclaim_memory);
    } else {
        vn_lsp::run_server(reclaim_memory);
    }
    Ok(())
}
