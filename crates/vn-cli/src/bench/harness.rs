use std::rc::Rc;
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;
use vn_core::ModuleId;
use vn_runtime::Vm;
use vn_types::FunctionProto;

use crate::error::CliError;

pub struct VmFactory<'a> {
    session: &'a vn_pipeline::Session,
    modules: Vec<(ModuleId, Vec<u8>)>,
    entry: Vec<u8>,
    print_silent: bool,
    capabilities: vn_pipeline::CapabilitySet,
}

pub struct Image {
    precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
    pub entry: Rc<FunctionProto>,
}

impl Image {
    pub fn with_entry(self, entry: FunctionProto) -> Self {
        Self {
            entry: Rc::new(entry),
            ..self
        }
    }
}

pub struct Run {
    pub machine: Vm,
    pub entry: Rc<FunctionProto>,
}

impl Run {
    pub fn complete(&mut self) -> Result<(), String> {
        vn_runtime::drive_entry(&mut self.machine, &self.entry)
            .map_err(|failure| failure.to_string())
    }
}

fn freeze(proto: &FunctionProto) -> Result<Vec<u8>, CliError> {
    postcard::to_allocvec(proto)
        .map_err(|e| CliError::fatal(format!("could not copy a compiled function: {e}")))
}

fn thaw(bytes: &[u8]) -> Rc<FunctionProto> {
    match postcard::from_bytes(bytes) {
        Ok(proto) => Rc::new(proto),
        Err(error) => unreachable!("a function serialized by this process reads back: {error}"),
    }
}

impl<'a> VmFactory<'a> {
    pub fn new(
        session: &'a vn_pipeline::Session,
        precompiled: &FxHashMap<ModuleId, Rc<FunctionProto>>,
        proto: &FunctionProto,
        print_silent: bool,
        capabilities: vn_pipeline::CapabilitySet,
    ) -> Result<Self, CliError> {
        let modules = precompiled
            .iter()
            .map(|(id, proto)| Ok((id.clone(), freeze(proto)?)))
            .collect::<Result<Vec<_>, CliError>>()?;
        Ok(Self {
            session,
            modules,
            entry: freeze(proto)?,
            print_silent,
            capabilities,
        })
    }

    pub fn load(&self) -> Image {
        Image {
            precompiled: Rc::new(
                self.modules
                    .iter()
                    .map(|(id, bytes)| (id.clone(), thaw(bytes)))
                    .collect(),
            ),
            entry: thaw(&self.entry),
        }
    }

    pub fn boot(&self, image: Image) -> Run {
        let mut machine = vn_runtime::boot_machine(
            self.session,
            image.precompiled,
            self.capabilities.clone(),
            false,
            vn_runtime::process_engine(),
        );
        machine.ctx.print_silent = self.print_silent;
        vn_runtime::enter_main(&mut machine, Rc::clone(&image.entry));
        Run {
            machine,
            entry: image.entry,
        }
    }

    pub fn build(&self) -> Run {
        self.boot(self.load())
    }

    pub fn build_silent(&self) -> Run {
        let mut run = self.build();
        run.machine.ctx.print_silent = true;
        run
    }

    pub fn run_once_silent(&self) -> Result<Run, String> {
        let mut run = self.build_silent();
        run.complete()?;
        Ok(run)
    }
}

fn compiled_keys() -> std::collections::BTreeSet<(String, usize)> {
    vn_jit_image::stats::take_records()
        .into_iter()
        .map(|r| (r.name, r.words))
        .collect()
}

pub fn time_n<F: Fn() -> Result<(), String>>(
    runs: usize,
    warmup: usize,
    f: F,
) -> Result<Vec<Duration>, CliError> {
    for _ in 0..warmup {
        f().map_err(|e| CliError::fatal(format!("bench warmup failed: {e}")))?;
    }

    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let start = Instant::now();
        f().map_err(|e| CliError::fatal(format!("bench run failed: {e}")))?;
        samples.push(start.elapsed());
    }
    Ok(samples)
}

pub fn time_n_freq_setup<T, S, F>(
    runs: usize,
    warmup: usize,
    setup: S,
    f: F,
) -> Result<(Vec<Duration>, Option<crate::cpu_freq::CpuFreq>, u64), CliError>
where
    S: Fn() -> T,
    F: Fn(&mut T) -> Result<(), String>,
{
    vn_jit_image::stats::start_recording();
    for _ in 0..warmup {
        let mut warm = setup();
        f(&mut warm).map_err(|e| CliError::fatal(format!("bench warmup failed: {e}")))?;
    }
    let warmed = compiled_keys();
    vn_jit_image::stats::start_recording();

    let mut samples = Vec::with_capacity(runs);
    let mut peak = None;
    for _ in 0..runs {
        let mut state = setup();
        let start = Instant::now();
        f(&mut state).map_err(|e| CliError::fatal(format!("bench run failed: {e}")))?;
        samples.push(start.elapsed());
        peak = crate::cpu_freq::keep_peak(peak, crate::cpu_freq::sample());
    }
    let tiered = compiled_keys().difference(&warmed).count() as u64;
    Ok((samples, peak, tiered))
}
