// Reference for Varn's fixed-width integers: Rust's checked arithmetic.
// Writes ints.vn (a program printing one result per line) and ints.exp.
use std::fmt::Write as _;
use std::fs;

macro_rules! ty {
    ($prog:ident, $exp:ident, $t:ty, $name:literal) => {{
        let (lo, hi) = (<$t>::MIN, <$t>::MAX);
        let mut vs: Vec<$t> = vec![lo, lo.wrapping_add(1), 0, 1, 2, 3, 7, hi - 1, hi, hi / 2, 100];
        for extra in [-1i128, -100, lo as i128 / 2 + 1] {
            if let Ok(v) = <$t>::try_from(extra) { vs.push(v); }
        }
        vs.sort();
        vs.dedup();
        writeln!($prog, "const a_{}: {}[] = [{}];", $name, $name,
            vs.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", ")).unwrap();
        writeln!($prog, "function g_{}(): void {{", $name).unwrap();
        let show = |r: Option<$t>| r.map_or("IntegerOverflow".to_string(), |v| v.to_string());
        let div = |a: $t, b: $t, rem: bool| -> String {
            if b == 0 { return "DivisionByZero".into(); }
            // Varn departs from Rust on one point: MIN % -1 is 0, a value that
            // exists and fits, instead of an overflow Rust inherits from idiv.
            if rem { return a.checked_rem(b).or_else(|| Some(0)).map_or_else(String::new, |v| v.to_string()); }
            show(a.checked_div(b))
        };
        for (i, &a) in vs.iter().enumerate() {
            for (j, &b) in vs.iter().enumerate() {
                let ops: [(&str, String); 8] = [
                    ("+", show(a.checked_add(b))), ("-", show(a.checked_sub(b))),
                    ("*", show(a.checked_mul(b))), ("/", div(a, b, false)),
                    ("%", div(a, b, true)), ("&", (a & b).to_string()),
                    ("|", (a | b).to_string()), ("^", (a ^ b).to_string()),
                ];
                for (op, want) in ops {
                    writeln!($prog, "  print(t(() => (a_{n}[{i}] {op} a_{n}[{j}]).toString()));", n = $name).unwrap();
                    writeln!($exp, "{want}").unwrap();
                }
                for (op, holds) in [("<", a < b), ("==", a == b), (">=", a >= b)] {
                    writeln!($prog, "  print(t(() => (a_{n}[{i}] {op} a_{n}[{j}]) ? \"t\" : \"f\"));", n = $name).unwrap();
                    writeln!($exp, "{}", if holds { "t" } else { "f" }).unwrap();
                }
            }
            if lo != 0 {
                writeln!($prog, "  print(t(() => (-a_{n}[{i}]).toString()));", n = $name).unwrap();
                writeln!($exp, "{}", show(a.checked_neg())).unwrap();
            }
        }
        writeln!($prog, "}}\ng_{}();", $name).unwrap();
    }};
}

fn main() {
    let mut prog = String::from("function t(f: () => str): str { try { return f(); } catch (e) { return e.name; } }\n");
    let mut exp = String::new();
    ty!(prog, exp, i8, "i8");
    ty!(prog, exp, i16, "i16");
    ty!(prog, exp, i32, "i32");
    ty!(prog, exp, i64, "int");
    ty!(prog, exp, u8, "u8");
    ty!(prog, exp, u16, "u16");
    ty!(prog, exp, u32, "u32");
    ty!(prog, exp, u64, "u64");
    fs::write("ints.vn", prog).unwrap();
    fs::write("ints.exp", exp).unwrap();
}
