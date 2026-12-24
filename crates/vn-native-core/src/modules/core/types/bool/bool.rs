use vn_macros::natives;

natives! {
    class bool {
        toString(this) => if this { "true".to_string() } else { "false".to_string() },
        valueOf(this) => this,
    }
}
