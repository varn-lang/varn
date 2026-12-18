use crate::closure::VmClosure;
use crate::exec::engine::Engine;
use crate::settings::ExecSettings;
use vn_types::ssa::CompileKind;
use vn_types::{FunctionProto, InstalledEntry, LoopsCode, OsrLookup, ResumeCode};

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
        if self.proto.jit_failed.get() || epoch == 0 {
            return;
        }

        let previous = if self.proto.jit_entry.get().is_some() {
            if self.proto.jit_epoch.get() == epoch {
                return;
            }
            let old_epoch = self.proto.jit_epoch.get();
            self.proto
                .jit_code
                .borrow_mut()
                .take()
                .map(|code| (old_epoch, code))
        } else {
            None
        };
        let helpers = super::table_build::build_jit_helpers(settings);
        let linker = crate::clif_link::CtxLinker;
        let _compiling = crate::cpu_profile::Activity::compiling();
        match engine.tiering.compile(
            &self.proto,
            &self.constants,
            helpers,
            &linker,
            CompileKind::Call,
        ) {
            Ok(compiled) => {
                self.proto.jit_epoch.set(epoch);
                self.proto.jit_entry.set(Some(compiled.entry));
                *self.proto.jit_code.borrow_mut() = Some(compiled.code);

                self.proto.jit_native_sig.set(compiled.native_sig);
                self.proto.jit_native.set(compiled.native);
                self.proto.jit_host.set(compiled.host);
                crate::clif_link::register_compiled(&self.proto, previous);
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
                            self.proto.name.as_deref().unwrap_or("<main>")
                        );
                    }
                }
            }
            Err(_) => {
                self.proto.jit_failed.set(true);
                self.proto.jit_entry.set(None);
                self.proto.jit_native.set(0);
                self.proto.jit_native_sig.set(0);
                self.proto.jit_host.set(0);
                self.proto.jit_epoch.set(0);
                if let Some((old_epoch, code)) = previous {
                    crate::clif_link::retire_code(old_epoch, code);
                }
            }
        }
    }

    pub(crate) fn osr_jit_fn(
        &self,
        req: vn_types::ssa::OsrRequest,
        engine: &Engine,
        settings: &ExecSettings,
    ) -> Option<vn_jit_image::JitFn> {
        let proto = &self.proto;
        let epoch = crate::clif_link::current_epoch();
        if epoch == 0 {
            return None;
        }
        let resume = proto
            .ssa
            .get()
            .is_some_and(|ssa| ssa.is_resume_entry(req.ip));
        let found = if resume {
            proto.resume_lookup(req.ip, epoch)
        } else {
            proto.loops_lookup(req.ip, epoch)
        };
        match found {
            OsrLookup::Ready(entry) => return Some(entry),
            OsrLookup::Unavailable => return None,
            OsrLookup::Uncompiled => {}
        }
        if !resume && (proto.is_generator || proto.is_async) {
            return None;
        }

        let kind = if resume {
            CompileKind::Resume(req.ip)
        } else {
            CompileKind::Loops
        };
        let helpers = super::table_build::build_jit_helpers(settings);
        let linker = crate::clif_link::CtxLinker;
        let _compiling = crate::cpu_profile::Activity::compiling();
        let compiled = engine
            .tiering
            .compile(proto, &self.constants, helpers, &linker, kind)
            .ok();
        let entries = compiled.as_ref().map(|c| c.loop_entries.clone());
        let installed = compiled.map(|c| {
            debug_assert_eq!(c.native, 0, "osr lowering must not publish a native entry");
            InstalledEntry {
                entry: c.entry,
                code: c.code,
            }
        });
        let available = installed.is_some();
        if resume {
            proto.remember_resume(ResumeCode {
                ip: req.ip,
                epoch,
                installed,
            });
        } else {
            *proto.jit_loops.borrow_mut() = Some(LoopsCode {
                epoch,
                installed: installed.zip(entries),
            });
        }
        if available {
            crate::clif_link::register_compiled(proto, None);
        }
        match if resume {
            proto.resume_lookup(req.ip, epoch)
        } else {
            proto.loops_lookup(req.ip, epoch)
        } {
            OsrLookup::Ready(entry) => Some(entry),
            OsrLookup::Unavailable | OsrLookup::Uncompiled => None,
        }
    }
}
