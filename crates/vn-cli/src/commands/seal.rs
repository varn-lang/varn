use vn_modules::attachment::Attachment;
use vn_pipeline::Session;

use crate::cli::SealArgs;
use crate::error::CliError;

pub fn execute(session: &Session, args: SealArgs) -> Result<(), CliError> {
    let image = session
        .distribution()
        .library
        .image_envelope()
        .ok_or_else(|| CliError::fatal("this vn has no standard library image to seal"))?
        .map_err(CliError::fatal)?;
    let host = std::env::current_exe()
        .map_err(|e| CliError::fatal(format!("cannot locate this executable: {e}")))?;
    Attachment::StdImage
        .write(&host, &args.out, &image)
        .map_err(CliError::fatal)?;
    eprintln!(
        "wrote {} with {} bytes of standard library",
        args.out.display(),
        image.len()
    );
    Ok(())
}
