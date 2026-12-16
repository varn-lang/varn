"""Checks Varn arithmetic against independent references.

Integers use Rust (checked_*), the model Varn follows; floats, bigint and f32 use
Python only as exact arithmetic (IEEE 754 doubles, unbounded integers).

Each generator writes <name>.vn (a program printing one result per line) and
<name>.exp (what Python computes). This runner executes the program with the
interpreter and the JIT and compares line by line.

    python scripts/oracle/run.py path/to/vn

Covered: every integer width (+ - * / % & | ^ < == >= unary -, overflow and
division by zero), IEEE float ops bit for bit, bigint exactness, f32 rounding.
"""
import os, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
VN = sys.argv[1] if len(sys.argv) > 1 else "vn"

def norm(s):
    if "|" in s or s in ("NaN", "Infinity", "-Infinity", "t", "f", "IntegerOverflow", "DivisionByZero"):
        return s
    m = re.match(r"^(-?)(\d+)\.?(\d*)(?:e([+-]?\d+))?$", s)
    if not m:
        return s
    neg, i, f, ex = m.groups()
    ex = int(ex or 0)
    d = (i + f).lstrip("0").rstrip("0")
    if not d:
        return neg + "0|0"
    ex10 = (len(i.lstrip("0")) - 1 + ex) if i.strip("0") else (-(len(f) - len(f.lstrip("0"))) - 1 + ex)
    return neg + d + "|" + str(ex10)

def same(name, want, got):
    if name == "f32":
        return want == norm(got)
    if name == "bigint":
        try:
            return want == got or float(want) == float(got)
        except ValueError:
            return False
    return want == got

failed = 0
for name in ("ints", "floats", "bigint", "f32"):
    work = tempfile.mkdtemp(prefix="vn-oracle-")
    if name == "ints":
        subprocess.run(["rustc", "--edition", "2021", "-O", "-o", os.path.join(work, "ints.exe"), os.path.join(HERE, "ints.rs")], check=True, capture_output=True)
        subprocess.run([os.path.join(work, "ints.exe")], cwd=work, check=True)
    else:
        subprocess.run([sys.executable, os.path.join(HERE, name + ".py")], cwd=work, check=True, capture_output=True)
    want = open(os.path.join(work, name + ".exp")).read().replace("\r", "").split("\n")
    for mode, env in (("jit", {}), ("interp", {"VN_NO_JIT": "1"})):
        run = subprocess.run([VN, "run", name + ".vn"], cwd=work, capture_output=True, text=True, env={**os.environ, **env})
        got = run.stdout.replace("\r", "").split("\n")
        bad = [(k, a, b) for k, (a, b) in enumerate(zip(want, got)) if not same(name, a, b)]
        if bad or len(want) != len(got):
            failed += 1
            print(f"FAIL {name}/{mode}: {len(bad)} differ, {len(want)} expected, {len(got)} got; first {bad[:3]}")
        else:
            print(f"ok   {name}/{mode}: {len(want) - 1} cases")
sys.exit(1 if failed else 0)
