fn main() {
    std::process::exit(vn_aot_rt::run(
        vn_toolchain::TOOLCHAIN,
        vn_aot_set_net::registry,
        &vn_aot_rt::APPENDED_TRAILER,
    ));
}
