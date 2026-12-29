use super::ctx::ExecCtx;
use super::scheduler::Reach;
use super::VmSuspend;
use vn_types::HeapRef;

impl ExecCtx {
    pub fn gc_backedge_safepoint(&mut self) {
        debug_assert!(crate::frame_store_abi::debug_check_stacks(&self.stack));
        if self.heap.needs_minor_gc() {
            self.run_minor_gc();
        }
        if self.heap.needs_gc() {
            self.trigger_gc();
        }
    }

    #[inline(always)]
    pub(crate) fn invoke_staged_native(
        &mut self,
        f: vn_types::NativeFn,
        mask: u64,
        arg_count: usize,
        skip_receiver: bool,
    ) -> vn_types::NativeFnResult {
        const INLINE: usize = 16;
        let take = arg_count.min(self.stage.len());
        let start = self.stage.len() - take;
        let skip = usize::from(skip_receiver && take > 0);
        if take <= INLINE {
            let mut buf = [crate::value::VmValue::null(); INLINE];
            buf[..take].copy_from_slice(&self.stage[start..]);
            self.stage.clear();
            self.invoke_native(f, mask, &buf[skip..take])
        } else {
            let args: Vec<crate::value::VmValue> = self.stage.drain(start..).collect();
            self.stage.clear();
            self.invoke_native(f, mask, &args[skip..])
        }
    }

    #[inline(always)]
    pub fn invoke_native(
        &mut self,
        f: vn_types::NativeFn,
        mask: u64,
        args: &[crate::value::VmValue],
    ) -> vn_types::NativeFnResult {
        self.native_outcome(f, mask, args).into_result()
    }

    #[inline(always)]
    pub(crate) fn native_outcome(
        &mut self,
        f: vn_types::NativeFn,
        mask: u64,
        args: &[crate::value::VmValue],
    ) -> vn_types::NativeOutcome {
        if mask != 0 && !vn_types::Sandbox::capabilities(self).has_mask(mask) {
            let callee = vn_types::NativeCallee { func: f, mask };
            return Err(crate::native_provider::natives().denied(callee, &*self)).into();
        }
        let lent = self.heap.cells.given(args);
        self.heap.cells.lend(&lent);
        let scope = self.heap.cells.enter_native();
        let result = if self.observes_natives() {
            self.observed_native(f, args)
        } else {
            f(self, args)
        };
        self.heap.cells.exit_native(scope);
        self.heap.cells.take_back(&lent);
        result
    }

    pub fn run_minor_gc(&mut self) {
        let _collecting = crate::cpu_profile::Activity::collecting();
        let start = std::time::Instant::now();
        let roots = self.gc_roots(Reach::Young);
        self.heap.minor_gc(&roots);
        super::scheduler::season(self.queue());
        self.heap.gc_time.add_minor(start.elapsed());
    }

    pub(crate) fn trigger_gc(&mut self) -> usize {
        let _collecting = crate::cpu_profile::Activity::collecting();
        let start = std::time::Instant::now();
        let roots = self.gc_roots(Reach::Whole);
        let freed = self.heap.collect(&roots);
        self.heap.gc_time.add_major(start.elapsed());
        freed
    }

    pub(crate) fn gc_roots(&self, reach: Reach) -> Vec<HeapRef> {
        let mut roots: Vec<HeapRef> = Vec::with_capacity(256);
        let value = |roots: &mut Vec<HeapRef>, v: crate::value::VmValue| {
            if v.is_heap() {
                roots.push(v.as_heap());
            }
        };
        let scope = super::scheduler::gc_scope(self, reach);
        for &owner in &scope.owners[1..] {
            unsafe { &*owner }.local_roots(&mut roots);
        }
        for cell in &scope.cells {
            cell.trace(&mut |v| value(&mut roots, v));
        }
        for &lazy in &scope.lazies {
            unsafe { &*lazy }.trace_values(&mut |v| value(&mut roots, v));
        }
        for state in &scope.gens {
            state.trace(&mut |v| value(&mut roots, v));
        }
        for &suspended in &scope.suspended {
            match unsafe { &*suspended } {
                super::scheduler::Suspended::Held(ctx, _) => ctx.local_roots(&mut roots),
                super::scheduler::Suspended::Frozen(frozen) => {
                    frozen.trace(&mut |v| value(&mut roots, v));
                }
            }
        }
        self.local_roots(&mut roots);
        roots.extend(self.heap.cells.native_roots());
        self.globals_ref().for_each(|v| value(&mut roots, v));
        for &v in self.modules_ref().values() {
            value(&mut roots, v);
        }
        for (_, v) in unsafe { &*self.modules.closures.get() }.values() {
            value(&mut roots, *v);
        }
        for (_, pool) in unsafe { &*self.modules.constants.get() }.values() {
            pool.iter().for_each(|&v| value(&mut roots, v));
        }
        for map in unsafe { &*self.modules.metadata.get() }.values() {
            map.values().for_each(|&v| value(&mut roots, v));
        }
        for reps in unsafe { &*self.hashable_keys.get() }.values() {
            reps.iter().for_each(|&v| value(&mut roots, v));
        }
        roots
    }

    fn local_roots(&self, roots: &mut Vec<HeapRef>) {
        let mut value = |v: crate::value::VmValue| {
            if v.is_heap() {
                roots.push(v.as_heap());
            }
        };
        self.stage.iter().for_each(|&v| value(v));
        for generator in self.running_generators() {
            generator.trace(&mut value);
            generator
                .owner
                .get()
                .map(crate::value::VmValue::from_heap)
                .into_iter()
                .for_each(&mut value);
        }
        value(self.jit.native_result);
        self.modules.exports.values().for_each(|&v| value(v));
        match &self.vm_suspend {
            Some(VmSuspend::Await { cell, .. }) => cell.trace(&mut value),
            None => {}
        }
        if let Some(output) = &self.task_output {
            output.trace(&mut value);
        }
        self.for_each_jit_slot(|slot| value(unsafe { *slot }));
        trace_stack(&self.stack, &self.frames, &mut value);
        for (_, uv) in self.open_upvalues.iter().chain(&self.detached_upvalues) {
            value(uv.as_value());
        }
        for (_, v) in &self.pending_constructors {
            value(*v);
        }
        for (_, v) in &self.pending_setters {
            value(*v);
        }
    }
}

pub(crate) fn trace_stack(
    stack: &crate::frame_store::FrameStore,
    frames: &[crate::frame::CallFrame],
    value: &mut dyn FnMut(crate::value::VmValue),
) {
    stack.dyn_.iter().for_each(|&v| value(v));
    stack
        .refs
        .iter()
        .flatten()
        .for_each(|&r| value(crate::value::VmValue::from_heap(r)));
    for frame in frames {
        let closure = frame.closure();
        closure.constants.iter().for_each(|&c| value(c));
        closure.upvalues.iter().for_each(|uv| value(uv.as_value()));
    }
}
