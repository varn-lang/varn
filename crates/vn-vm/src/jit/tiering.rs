use crate::closure::VmClosure;
use crate::exec::engine::{Engine, Tiered};
use crate::settings::ExecSettings;
use vn_types::mir::CompileKind;
use vn_types::{CodeState, FunctionProto, InstalledEntry, OsrCode, OsrLookup, PendingCompile};

impl VmClosure {
    fn tier_threshold(proto: &FunctionProto, settings: &ExecSettings) -> u32 {
        if !proto.has_backedge() {
            settings.tier_straight
        } else if proto.loops_enter_mid_run() {
            settings.tier_loop
        } else {
            settings.tier_loop.min(1)
        }
    }

    #[inline(always)]
    pub fn jit_fn(&self) -> Option<vn_jit_image::JitFn> {
        if self.proto.jit_epoch.get() != crate::clif_link::current_epoch() {
            return None;
        }
        self.proto.jit_entry.get()
    }

    pub(crate) fn hot_jit_fn(
        &self,
        engine: &Engine,
        settings: &ExecSettings,
    ) -> Option<vn_jit_image::JitFn> {
        if let Some(f) = self.jit_fn() {
            vn_jit_image::JitStats::bump(&vn_jit_image::JIT_STATS.jit_cached);
            return Some(f);
        }
        if self.proto.jit_failed.get() {
            return None;
        }
        if !engine.tiering.eager() {
            let n = self.proto.jit_entry_count.get() + 1;
            self.proto.jit_entry_count.set(n);
            if n < Self::tier_threshold(&self.proto, settings) {
                return None;
            }
        }
        self.compile_jit(engine, settings);
        self.jit_fn()
    }

    pub(crate) fn compile_jit(&self, engine: &Engine, settings: &ExecSettings) {
        let epoch = crate::clif_link::current_epoch();
        let proto = &self.proto;
        if proto.jit_failed.get()
            || epoch == 0
            || (proto.jit_entry.get().is_some() && proto.jit_epoch.get() == epoch)
        {
            return;
        }
        let pending = proto
            .jit_pending
            .borrow()
            .as_ref()
            .filter(|(at, _)| *at == epoch)
            .map(|(_, job)| job.clone());
        if pending.as_ref().is_some_and(|job| job.in_flight()) {
            return;
        }
        match self.tier(engine, settings, CompileKind::Call, pending.as_deref()) {
            Tiered::Pending(job) => *proto.jit_pending.borrow_mut() = Some((epoch, job)),
            Tiered::Ready(compiled) => self.publish(compiled, epoch, settings),
            Tiered::Failed => {
                proto.jit_pending.take();
                proto.jit_failed.set(true);
                if let Some(previous) = self.withdraw() {
                    crate::clif_link::retire_code(previous.0, previous.1);
                }
            }
        }
    }

    fn tier(
        &self,
        engine: &Engine,
        settings: &ExecSettings,
        kind: CompileKind,
        pending: Option<&dyn PendingCompile>,
    ) -> Tiered {
        let _compiling = crate::cpu_profile::Activity::compiling();
        let _label = vn_jit_image::timeline::enter(vn_jit_image::timeline::label_of(
            self.proto.name.as_deref(),
            kind,
        ));
        let _timed = vn_jit_image::timeline::span(vn_jit_image::timeline::Stage::Request);
        let started = std::time::Instant::now();
        let tiered = engine.tiering.compile(
            &self.proto,
            &self.constants,
            super::table_build::build_jit_helpers(settings),
            &crate::clif_link::CtxLinker,
            kind,
            pending,
        );
        vn_jit_image::JIT_STATS.stall_time_ns.fetch_add(
            started.elapsed().as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        tiered
    }

    fn withdraw(&self) -> Option<(u64, std::rc::Rc<dyn std::any::Any>)> {
        let proto = &self.proto;
        let epoch = proto.jit_epoch.get();
        proto.jit_entry.set(None);
        proto.jit_native.set(0);
        proto.jit_native_sig.set(0);
        proto.jit_host.set(0);
        proto.jit_epoch.set(0);
        proto.jit_code.borrow_mut().take().map(|code| (epoch, code))
    }

    fn publish(&self, compiled: vn_jit_image::Compiled, epoch: u64, settings: &ExecSettings) {
        let previous = self.withdraw();
        let proto = &self.proto;
        proto.jit_pending.take();
        proto.jit_epoch.set(epoch);
        proto.jit_entry.set(Some(compiled.entry));
        *proto.jit_code.borrow_mut() = Some(compiled.code);
        proto.jit_native_sig.set(compiled.native_sig);
        proto.jit_native.set(compiled.native);
        let takes_plain_args = !(proto.is_generator || proto.is_async || proto.has_rest);
        proto
            .jit_host
            .set(if takes_plain_args { compiled.host } else { 0 });
        crate::clif_link::register_compiled(proto, previous);
        if let Some(path) = &settings.jit_syms {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(
                    file,
                    "{:x} {:x} {:x} {}",
                    compiled.entry as usize,
                    compiled.native,
                    compiled.host,
                    proto.name.as_deref().unwrap_or("<main>")
                );
            }
        }
    }

    pub(crate) fn osr_jit_fn(
        &self,
        req: vn_types::mir::OsrRequest,
        engine: &Engine,
        settings: &ExecSettings,
    ) -> Option<vn_jit_image::JitFn> {
        let proto = &self.proto;
        let epoch = crate::clif_link::current_epoch();
        if epoch == 0 {
            return None;
        }
        let unit = proto.osr_unit(req.ip)?;
        let pending = match proto.osr_lookup(unit, epoch) {
            OsrLookup::Ready(entry) => return Some(entry),
            OsrLookup::Unavailable => return None,
            OsrLookup::Uncompiled => None,
            OsrLookup::Pending(job) => {
                if job.in_flight() {
                    return None;
                }
                Some(job)
            }
        };
        if pending.is_none()
            && matches!(unit, CompileKind::Loops(_))
            && (proto.is_generator || proto.is_async)
        {
            return None;
        }

        self.compile_unit(unit, epoch, engine, settings, pending.as_deref());
        if let CompileKind::Loops(nest) = unit {
            self.compile_ahead(nest, epoch, engine, settings);
        }
        match proto.osr_lookup(unit, epoch) {
            OsrLookup::Ready(entry) => Some(entry),
            OsrLookup::Uncompiled | OsrLookup::Pending(_) | OsrLookup::Unavailable => None,
        }
    }

    fn compile_ahead(&self, nest: u32, epoch: u64, engine: &Engine, settings: &ExecSettings) {
        if !vn_jit_image::config().background {
            return;
        }
        let next = self.proto.mir.get().and_then(|mir| mir.nest_after(nest));
        let Some(unit) = next.map(CompileKind::Loops) else {
            return;
        };
        if matches!(self.proto.osr_lookup(unit, epoch), OsrLookup::Uncompiled) {
            self.compile_unit(unit, epoch, engine, settings, None);
        }
    }

    fn compile_unit(
        &self,
        unit: CompileKind,
        epoch: u64,
        engine: &Engine,
        settings: &ExecSettings,
        pending: Option<&dyn PendingCompile>,
    ) {
        let tiered = self.tier(engine, settings, unit, pending);
        let ready = matches!(tiered, Tiered::Ready(_));
        let state = match tiered {
            Tiered::Pending(job) => CodeState::Pending(job),
            Tiered::Failed => CodeState::Failed,
            Tiered::Ready(compiled) => {
                debug_assert_eq!(
                    compiled.native, 0,
                    "osr lowering must not publish a native entry"
                );
                CodeState::Ready(InstalledEntry {
                    entry: compiled.entry,
                    code: compiled.code,
                })
            }
        };
        self.proto.remember_osr(OsrCode { unit, epoch, state });
        if ready {
            crate::clif_link::register_compiled(&self.proto, None);
        }
    }
}
