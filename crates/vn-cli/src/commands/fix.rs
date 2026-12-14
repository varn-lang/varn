use crate::cli::FixArgs;
use crate::error::CliError;
use std::fs;
use std::path::{Path, PathBuf};
use vn_core::term::terminal;

pub fn execute(session: &vn_pipeline::Session, args: FixArgs) -> Result<(), CliError> {
    let project = session.project();
    let targets: Vec<&str> = if args.paths.is_empty() {
        vec!["."]
    } else {
        args.paths.iter().map(String::as_str).collect()
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for target in &targets {
        files.extend(crate::discover::vn_files(
            Path::new(target),
            crate::discover::Depth::Recursive,
            &project.manifest.fmt.clone(),
            &project.root,
        )?);
    }
    files.sort();
    files.dedup();

    let mut changed = 0usize;
    let mut edits = 0usize;
    let mut failed = 0usize;
    for file in &files {
        let path = file.to_string_lossy().to_string();
        let text = fs::read_to_string(file)
            .map_err(|e| CliError::fatal(format!("Failed to read {}: {e}", file.display())))?;
        match session.migrate(&path, &text) {
            Ok((rewritten, applied)) if applied > 0 => {
                changed += 1;
                edits += applied;
                if args.check {
                    println!("{path}: {applied} replacement(s) pending");
                } else {
                    fs::write(file, &rewritten).map_err(|e| {
                        CliError::fatal(format!("Failed to write {}: {e}", file.display()))
                    })?;
                    println!("{path}: {applied} replacement(s) applied");
                }
            }
            Ok(_) => {}
            Err(message) => {
                terminal::error(format!("{path}:{message}"));
                failed += 1;
            }
        }
    }

    terminal::tagged(
        "Varn",
        format_args!(
            "{} file(s) scanned, {changed} {}, {edits} replacement(s)",
            files.len(),
            if args.check { "to migrate" } else { "migrated" }
        ),
    );
    if failed > 0 {
        return Err(CliError::fatal(format!(
            "{failed} file(s) could not be analyzed"
        )));
    }
    if args.check && changed > 0 {
        return Err(CliError::Summary {
            message: format!("{changed} file(s) need `vn fix`"),
            exit: crate::exit::ExitCode::Diagnostics,
        });
    }
    Ok(())
}
