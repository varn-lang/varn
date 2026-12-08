use crate::cli::LspArgs;
use crate::error::CliError;

fn reclaim_memory() {
    unsafe { libmimalloc_sys::mi_collect(true) }
}

pub fn execute(args: LspArgs) -> Result<(), CliError> {
    if let Some(port) = args.port {
        vn_lsp::run_server_tcp(
            vn_toolchain::TOOLCHAIN,
            &format!("127.0.0.1:{port}"),
            reclaim_memory,
        );
    } else if let Some(tcp) = args.tcp {
        vn_lsp::run_server_tcp(vn_toolchain::TOOLCHAIN, &tcp, reclaim_memory);
    } else {
        vn_lsp::run_server(vn_toolchain::TOOLCHAIN, reclaim_memory);
    }
    Ok(())
}
