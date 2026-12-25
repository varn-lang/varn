#[cfg(not(feature = "dhat-heap"))]
#[global_allocator]
static ALLOC: allocator::Mimalloc = allocator::Mimalloc;

#[cfg(feature = "dhat-heap")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[cfg(not(feature = "dhat-heap"))]
mod allocator;
mod bench;
mod bootstrap;
mod cli;
mod code_store;
mod commands;
mod cpu_freq;
mod debug_print;
mod discover;
mod dispatch;
mod doctor_impl;
mod error;
mod exec;
mod exit;
mod formatter;
mod ice;
mod inspect;
mod peak_memory;
mod pm;
mod policy;
mod source_name;
mod std_source;
mod std_stamp;
mod tester;

use clap::Parser;
use cli::Cli;

use std::process;
use vn_core::term::terminal;

fn main() {
    #[cfg(feature = "dhat-heap")]
    let _profiler = dhat::Profiler::new_heap();

    ice::install();
    let settings = vn_core::env::install_from_process_or_exit();
    let cli = Cli::parse_from(cli::with_implicit_run(std::env::args().collect()));
    vn_runtime::configure_process(settings, cli.command.jit_cache(settings.jit_cache));

    match std::thread::Builder::new()
        .stack_size(vn_runtime::STACK_BYTES)
        .spawn(move || run_cli(cli))
    {
        Ok(handle) => {
            if handle.join().is_err() {
                process::exit(exit::ExitCode::Internal.code());
            }
        }
        Err(e) => {
            eprintln!("failed to spawn the VM thread: {e}");
            std::process::exit(1);
        }
    }
}

fn run_cli(cli: Cli) {
    let project = match dispatch::project_for(&cli.command) {
        Ok(project) => project,
        Err(e) => {
            terminal::error(&e);
            process::exit(e.exit_code().code());
        }
    };
    let session = bootstrap::session(&cli.command, cli.std.as_deref(), project);

    if let Err(e) = bootstrap::require_std(&cli.command, &session) {
        terminal::error(&e);
        process::exit(e.exit_code().code());
    }

    let result = dispatch::run(cli.command, &session);
    vn_core::writeback::drain();
    vn_runtime::report_alloc_profile();
    vn_jit_image::timeline::report();

    if let Err(e) = result {
        match e.exit_code() {
            exit::ExitCode::Diagnostics | exit::ExitCode::Uncaught => eprintln!("{e}"),
            exit::ExitCode::Fatal | exit::ExitCode::Usage | exit::ExitCode::Internal => {
                terminal::error(&e)
            }
        }
        process::exit(e.exit_code().code());
    }
}
