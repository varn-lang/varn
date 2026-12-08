use crate::error::CliError;

pub fn execute(session: &vn_pipeline::Session) -> Result<(), CliError> {
    crate::doctor_impl::run_doctor(&session.distribution().library)
}
