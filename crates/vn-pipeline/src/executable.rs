use rustc_hash::FxHashMap;
use std::rc::Rc;
use vn_compiler::FunctionProto;
use vn_core::ModuleId;
use vn_types::{CompiledProgram, TestEntry};

use crate::PipelineError;

pub struct Executable {
    pub entry_proto: FunctionProto,
    pub precompiled: Rc<FxHashMap<ModuleId, Rc<FunctionProto>>>,
    pub program: CompiledProgram,
    pub deps: FxHashMap<String, Vec<String>>,
    pub tests: Vec<TestEntry>,
}

pub(crate) fn precompiled_modules(
    program: &CompiledProgram,
) -> Rc<FxHashMap<ModuleId, Rc<FunctionProto>>> {
    let mut precompiled: FxHashMap<ModuleId, Rc<FunctionProto>> = FxHashMap::default();
    for (path, proto) in &program.modules {
        if *path != program.entry_path {
            precompiled.insert(ModuleId::from_canonical_str(path), Rc::new(proto.clone()));
        }
    }
    Rc::new(precompiled)
}

impl Executable {
    pub fn from_program(program: CompiledProgram) -> Result<Executable, PipelineError> {
        let entry_proto = program
            .entry_proto()
            .cloned()
            .ok_or_else(|| PipelineError::internal("entry module not found in the program"))?;

        Ok(Executable {
            entry_proto,
            precompiled: precompiled_modules(&program),
            tests: program.tests.clone(),
            program,
            deps: FxHashMap::default(),
        })
    }
}
