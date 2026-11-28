use crate::dispatch::NativeGroup;

macro_rules! native_modules {
    ($($module:ident = $path:literal;)*) => {
        $(
            #[path = $path]
            pub mod $module;
        )*
    };
}

native_modules! {
    compress = "runtime/compress/compress.rs";
    crypto = "runtime/crypto/crypto.rs";
    csv = "runtime/csv/csv.rs";
    errors = "core/errors/errors.rs";
    ffi = "runtime/ffi/ffi.rs";
    fs = "runtime/fs/fs.rs";
    globals = "core/globals/globals.rs";
    gpu = "runtime/gpu/gpu.rs";
    io = "runtime/io/io.rs";
    json = "runtime/json/json.rs";
    math = "runtime/math/math.rs";
    net = "runtime/net/net.rs";
    path = "runtime/path/path.rs";
    process = "runtime/process/process.rs";
    reflect = "runtime/reflect/reflect.rs";
    sqlite = "runtime/sqlite/sqlite.rs";
    stderror = "runtime/error/error.rs";
    sys = "runtime/sys/sys.rs";
    task = "runtime/task/task.rs";
    testing = "runtime/testing/testing.rs";
    text = "runtime/text/text.rs";
    time = "runtime/time/time.rs";
    types = "core/types/mod.rs";
    ui = "runtime/ui/ui.rs";
    ws = "runtime/ws/ws.rs";
}

pub static CORE: NativeGroup = NativeGroup {
    name: "core",
    entries: &[
        errors::NATIVE_ENTRIES,
        globals::NATIVE_ENTRIES,
        types::array::NATIVE_ENTRIES,
        types::bigint::NATIVE_ENTRIES,
        types::bool::NATIVE_ENTRIES,
        types::bytes::NATIVE_ENTRIES,
        types::char::NATIVE_ENTRIES,
        types::decimal::NATIVE_ENTRIES,
        types::fixed_float::NATIVE_ENTRIES,
        types::fixed_int::NATIVE_ENTRIES,
        types::float::NATIVE_ENTRIES,
        types::int::NATIVE_ENTRIES,
        types::iteration::NATIVE_ENTRIES,
        types::map::NATIVE_ENTRIES,
        types::range::NATIVE_ENTRIES,
        types::regex::NATIVE_ENTRIES,
        types::set::NATIVE_ENTRIES,
        types::string::NATIVE_ENTRIES,
    ],
};

pub static NET: NativeGroup = NativeGroup {
    name: "net",
    entries: &[net::NATIVE_ENTRIES, net::http_parser::HTTPMETHOD_ENTRIES],
};

pub static SQLITE: NativeGroup = NativeGroup {
    name: "sqlite",
    entries: &[sqlite::NATIVE_ENTRIES],
};

pub static COMPRESS: NativeGroup = NativeGroup {
    name: "compress",
    entries: &[compress::NATIVE_ENTRIES],
};

pub static UI: NativeGroup = NativeGroup {
    name: "ui",
    entries: &[
        ui::NATIVE_ENTRIES,
        ui::UIEVENTKIND_ENTRIES,
        ui::UIINJECTKIND_ENTRIES,
        ui::UICONTROLKIND_ENTRIES,
    ],
};

pub static GPU: NativeGroup = NativeGroup {
    name: "gpu",
    entries: &[gpu::NATIVE_ENTRIES],
};

pub static FFI: NativeGroup = NativeGroup {
    name: "ffi",
    entries: &[ffi::NATIVE_ENTRIES],
};

pub static LIGHT: NativeGroup = NativeGroup {
    name: "light",
    entries: &[
        crypto::NATIVE_ENTRIES,
        csv::NATIVE_ENTRIES,
        fs::NATIVE_ENTRIES,
        fs::FILEMODE_ENTRIES,
        fs::SEEKORIGIN_ENTRIES,
        io::NATIVE_ENTRIES,
        json::NATIVE_ENTRIES,
        math::NATIVE_ENTRIES,
        path::NATIVE_ENTRIES,
        process::NATIVE_ENTRIES,
        reflect::NATIVE_ENTRIES,
        stderror::NATIVE_ENTRIES,
        sys::NATIVE_ENTRIES,
        task::NATIVE_ENTRIES,
        testing::NATIVE_ENTRIES,
        text::NATIVE_ENTRIES,
        time::NATIVE_ENTRIES,
        ws::NATIVE_ENTRIES,
        ws::WSOPCODE_ENTRIES,
    ],
};
