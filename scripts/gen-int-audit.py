#!/usr/bin/env python3
"""Generates the integer-arithmetic audit tests (tests/int-audit-*.test.vn).

The oracle below is an independent model of Varn's integer semantics written
with Python's arbitrary-precision integers:

  * `+ - * ** unary-` leave the width's range -> IntegerOverflow, never wrap.
  * `/` truncates toward zero, `%` and `rem` keep the dividend's sign, `mod`
    is Euclidean; a zero divisor is DivisionByZero, MIN / -1 is IntegerOverflow.
  * shift amounts are 0..=63 whatever the width (otherwise RangeError);
    `<<` drops the bits that leave the width, `>>` is arithmetic and `>>>`
    logical over the width.
  * `as` between widths is exact or IntegerOverflow; there is no wrapping cast.

Each generated file carries the expected result of every case, so the tests
need no oracle at run time. Regenerate with:

  python scripts/gen-int-audit.py
  vn fmt tests/int-audit-*.test.vn
"""
import json, os, sys
TYPES = {'i8':(8,True),'i16':(16,True),'i32':(32,True),'int':(64,True),'u8':(8,False),'u16':(16,False),'u32':(32,False),'u64':(64,False)}
def rng(t):
    b,s=TYPES[t]
    return (-(1<<(b-1)),(1<<(b-1))-1) if s else (0,(1<<b)-1)
def values(t):
    lo,hi=rng(t); b,s=TYPES[t]
    c={lo,lo+1,lo+2,-1,0,1,2,3,5,7,10,hi-2,hi-1,hi,hi//2,hi//2+1,lo//2,100,127,128,255,256,1000,(1<<(b//2)),(1<<(b//2))-1,hi-(hi>>2)}
    v=sorted(x for x in c if lo<=x<=hi)
    if len(v)>18:
        keep=[x for x in v if x in (lo,lo+1,lo+2,-1,0,1,2,3,hi-2,hi-1,hi,hi//2,hi//2+1,lo//2,127,128,255,256,10,100)]
        v=sorted(set(keep))
    return v
def lit(t,x):
    lo,hi=rng(t)
    if x==lo and lo<0: return f"{t}.MIN_VALUE"
    if x==hi and TYPES[t][0]==64: return f"{t}.MAX_VALUE"
    return str(x) if x>=0 else f"({x})"
def wrap(t,x):
    b,s=TYPES[t]; x&=(1<<b)-1
    if s and x>=1<<(b-1): x-=1<<b
    return x
def inr(t,x):
    lo,hi=rng(t); return lo<=x<=hi
def chk(t,x): return str(x) if inr(t,x) else "IntegerOverflow"
def tdiv(a,b):
    q=abs(a)//abs(b); return q if (a<0)==(b<0) else -q
def trem(a,b): return a-b*tdiv(a,b)
def hexs(x,base):
    d={16:'x',2:'b',8:'o'}[base]; return ('-' if x<0 else '')+format(abs(x),d)
def lz(t,x):
    b,_=TYPES[t]; u=x&((1<<b)-1); return b-u.bit_length()
def tz(t,x):
    b,_=TYPES[t]; u=x&((1<<b)-1)
    return b if u==0 else (u&-u).bit_length()-1
def swap(t,x):
    b,_=TYPES[t]; u=x&((1<<b)-1); n=b//8
    r=int.from_bytes(u.to_bytes(n,'little'),'big'); return wrap(t,r)
def rotl(t,x,n):
    b,_=TYPES[t]
    if n<0: return "RangeError"
    n%=b; u=x&((1<<b)-1); r=((u<<n)|(u>>(b-n)))&((1<<b)-1) if n else u; return str(wrap(t,r))
def rotr(t,x,n):
    b,_=TYPES[t]
    if n<0: return "RangeError"
    return rotl(t,x,(b-(n%b))%b)
def fl(x):
    """Formats a float the way Varn prints it: shortest round-trip digits, plain
    decimal below 1e21 and `<digits>e<exp>` from there on."""
    from decimal import Decimal
    f = float(x)
    if f != f or f in (float("inf"), float("-inf")):
        return repr(f)
    sign, digits, exp = Decimal(repr(f)).as_tuple()
    digits = "".join(map(str, digits)).rstrip("0") or "0"
    point = len("".join(map(str, Decimal(repr(f)).as_tuple().digits))) + exp  # decimal point position
    point = point if digits != "0" else 1
    if abs(f) >= 1e21:
        mant = digits[0] + ("." + digits[1:] if len(digits) > 1 else "")
        return ("-" if sign else "") + mant + "e" + str(point - 1)
    if point <= 0:
        text = "0." + "0" * (-point) + digits
    elif point >= len(digits):
        text = digits + "0" * (point - len(digits)) + ".0"
    else:
        text = digits[:point] + "." + digits[point:]
    return ("-" if sign else "") + text
# binary ops: name -> (varn_expr_template, model(t,a,b)->str)
def op_pow(t,a,b):
    if b<0: return "RangeError"
    if a in(0,1): return chk(t,a**b if b else 1)
    if a==-1: return chk(t,(-1)**b)
    if b>200: return "IntegerOverflow"
    return chk(t,a**b)
def shl(t,a,b):
    bits,_=TYPES[t]
    if b<0 or b>63: return "RangeError"
    return str(wrap(t,a<<b))
def shr(t,a,b):
    bits,_=TYPES[t]
    if b<0 or b>63: return "RangeError"
    return str(a>>b)
def ushr(t,a,b):
    bits,_=TYPES[t]
    if b<0 or b>63: return "RangeError"
    return str(wrap(t,(a&((1<<bits)-1))>>b))
def sat(t,x):
    lo,hi=rng(t); return str(min(max(x,lo),hi))
def divop(f):
    def g(t,a,b):
        if b==0: return "DivisionByZero"
        return chk(t,f(a,b))
    return g
def euclid(a,b):
    r=a%abs(b); return r
def modf(t,a,b):
    if b==0: return "DivisionByZero"
    return chk(t,euclid(a,b))
def remf(t,a,b):
    if b==0: return "DivisionByZero"
    return str(trem(a,b))
def ceild(a,b):
    return -((-a)//b) if True else 0
BIN=[
 ('add','{a} + {b}',lambda t,a,b: chk(t,a+b)),
 ('sub','{a} - {b}',lambda t,a,b: chk(t,a-b)),
 ('mul','{a} * {b}',lambda t,a,b: chk(t,a*b)),
 ('div','{a} / {b}',divop(tdiv)),
 ('rem','{a} % {b}',remf),
 ('pow','{a} ** {b}',op_pow),
 ('shl','{a} << {b}',shl),
 ('shr','{a} >> {b}',shr),
 ('ushr','{a} >>> {b}',ushr),
 ('and','{a} & {b}',lambda t,a,b: str(a&b)),
 ('or','{a} | {b}',lambda t,a,b: str(a|b)),
 ('xor','{a} ^ {b}',lambda t,a,b: str(a^b)),
 ('lt','{a} < {b}',lambda t,a,b: str(a<b).lower()),
 ('le','{a} <= {b}',lambda t,a,b: str(a<=b).lower()),
 ('gt','{a} > {b}',lambda t,a,b: str(a>b).lower()),
 ('ge','{a} >= {b}',lambda t,a,b: str(a>=b).lower()),
 ('eq','{a} == {b}',lambda t,a,b: str(a==b).lower()),
 ('ne','{a} != {b}',lambda t,a,b: str(a!=b).lower()),
 ('wadd','{a}.wrappingAdd({b})',lambda t,a,b: str(wrap(t,a+b))),
 ('wsub','{a}.wrappingSub({b})',lambda t,a,b: str(wrap(t,a-b))),
 ('wmul','{a}.wrappingMul({b})',lambda t,a,b: str(wrap(t,a*b))),
 ('sadd','{a}.saturatingAdd({b})',lambda t,a,b: sat(t,a+b)),
 ('ssub','{a}.saturatingSub({b})',lambda t,a,b: sat(t,a-b)),
 ('smul','{a}.saturatingMul({b})',lambda t,a,b: sat(t,a*b)),
 ('cadd','{a}.checkedAdd({b})',lambda t,a,b: str(a+b) if inr(t,a+b) else "null"),
 ('csub','{a}.checkedSub({b})',lambda t,a,b: str(a-b) if inr(t,a-b) else "null"),
 ('cmul','{a}.checkedMul({b})',lambda t,a,b: str(a*b) if inr(t,a*b) else "null"),
 ('mdiv','{a}.div({b})',divop(tdiv)),
 ('mfloor','{a}.floorDiv({b})',divop(lambda a,b: a//b)),
 ('mceil','{a}.ceilDiv({b})',divop(lambda a,b: -((-a)//b))),
 ('mrem','{a}.rem({b})',remf),
 ('mmod','{a}.mod({b})',modf),
 ('mmin','{a}.min({b})',lambda t,a,b: str(min(a,b))),
 ('mmax','{a}.max({b})',lambda t,a,b: str(max(a,b))),
]
EXPS=[0,1,2,3,5,7,8,10,15,31,32,62,63,64,100,-1]
POW=[('mpow','{a}.pow({b})',lambda t,a,b: op_pow(t,a,b))]
ROT=[('rotl','{a}.rotateLeft({b})',rotl),('rotr','{a}.rotateRight({b})',rotr)]
AMTS=[-1,0,1,2,3,7,8,9,15,16,17,31,32,33,63,64,65,100,1000]
def un(t):
    s=TYPES[t][1]
    L=[
     ('not','(~{a})',lambda t,a: str(~a if s else rng(t)[1]-a)),
     ('toStr','{a}.toString()',lambda t,a: str(a)),
     ('hex','{a}.toHex()',lambda t,a: hexs(a,16)),
     ('bin','{a}.toBinary()',lambda t,a: hexs(a,2)),
     ('oct','{a}.toOctal()',lambda t,a: hexs(a,8)),
     ('ones','{a}.countOnes()',lambda t,a: str(bin(a&((1<<TYPES[t][0])-1)).count('1'))),
     ('lz','{a}.leadingZeros()',lambda t,a: str(lz(t,a))),
     ('tz','{a}.trailingZeros()',lambda t,a: str(tz(t,a))),
     ('swap','{a}.swapBytes()',lambda t,a: str(swap(t,a))),
     ('even','{a}.isEven()',lambda t,a: str(a%2==0).lower()),
     ('odd','{a}.isOdd()',lambda t,a: str(a%2!=0).lower()),
     ('toInt','{a}.toInt()',lambda t,a: chk('int',a)),
     ('toFloat','{a}.toFloat()',lambda t,a: fl(a)),
     ('valueOf','{a}.valueOf()',lambda t,a: str(a)),
    ]
    if s:
        L+=[('neg','(-{a})',lambda t,a: chk(t,-a)),
            ('abs','{a}.abs()',lambda t,a: chk(t,abs(a))),
            ('negate','{a}.negate()',lambda t,a: chk(t,-a)),
            ('sign','{a}.sign()',lambda t,a: str((a>0)-(a<0)))]
    if t=='int':
        L+=[('bnot','{a}.bitwiseNot()',lambda t,a: str(~a)),('safe','int.isSafeInteger({a})',lambda t,a: str(abs(a)<=2**53-1).lower())]
    return L

NL = chr(10)
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests")
HEADER = [
    "// Generated by scripts/gen-int-audit.py from an independent oracle. Do not edit by hand.",
    'import { describe, it, expect } from "std:test";',
    "",
    "function r(f: () => str): str {",
    "    try {",
    "        return f()",
    "    } catch(e) {",
    "        return e.name",
    "    }",
    "}",
    "",
    "",
]

DIFF = [
    "// Names every case whose result differs from the expected list.",
    "function diff(got: str[], want: str): str {",
    '    const w = want.split(",");',
    '    let bad = "";',
    "    if (got.length != w.length) {",
    '        return `expected ${w.length} results, got ${got.length}`',
    "    }",
    "    for (let k = 0; k < w.length; k++) {",
    "        if (got[k] != w[k]) {",
    '            bad += `[${k}] got ${got[k]} want ${w[k]}; `',
    "        }",
    "    }",
    "    return bad",
    "}",
    "",
]

def header(diff=True):
    return list(HEADER) + (list(DIFF) if diff else [])

def cvalues(t):
    lo, hi = rng(t)
    c = {lo, lo + 1, lo // 2, -1, 0, 1, 2, 3, 10, 127, 128, 255, hi // 2, hi - 1, hi}
    return sorted(x for x in c if lo <= x <= hi)

import re
_SNAKE = re.compile(r"[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+")

def camel(match):
    word = match.group(0)
    if word.upper() == word:
        return word
    head, *tail = word.split("_")
    return head + "".join(part[:1].upper() + part[1:] for part in tail)

def write(name, lines):
    """Writes a generated test with camelCase names, as `vn lint` requires."""
    path = os.path.join(OUT, name)
    text = _SNAKE.sub(camel, NL.join(lines))
    with open(path, "w", encoding="utf-8", newline=NL) as f:
        f.write(text + NL)

def case(title, runner_lines, want):
    """One `it`: runner_lines fill `got`; `want` is the expected results."""
    out = [f'    await it("{title}", async () => {{', "        const got: str[] = [];"]
    out += ["        " + l for l in runner_lines]
    out.append(f'        expect(diff(got, "{",".join(want)}")).toBe("");')
    out.append("    });")
    return out

def grid_runner(fn, n, m, xs="V", ys="V"):
    return [f"for (let i = 0; i < {n}; i++) {{",
            f"    for (let j = 0; j < {m}; j++) {{",
            f"        const x = {xs}[i];",
            f"        const y = {ys}[j];",
            f"        got.push(r(() => {fn}(x, y)));",
            "    }", "}"]

def line_runner(fn, n, xs="V"):
    return [f"for (let i = 0; i < {n}; i++) {{",
            f"    const x = {xs}[i];",
            f"    got.push(r(() => {fn}(x)));",
            "}"]

def width_file(t):
    V = cvalues(t); n = len(V)
    L = header()
    L.append(f"const V: {t}[] = [{', '.join(lit(t, x) for x in V)}];")
    L.append(f"const EXP: int[] = [{', '.join(lit('int', x) for x in EXPS)}];")
    L.append(f"const AMT: int[] = [{', '.join(lit('int', x) for x in AMTS)}];")
    L.append("")
    body = []
    for name, tpl, m in BIN:
        L.append(f"function f_{name}(a: {t}, b: {t}): str {{ return `${{{tpl.format(a='a', b='b')}}}` }}")
        body += case(f"{name}", grid_runner(f"f_{name}", n, n), [m(t, a, b) for a in V for b in V])
    for name, tpl, m in POW:
        L.append(f"function f_{name}(a: {t}, e: int): str {{ return `${{{tpl.format(a='a', b='e')}}}` }}")
        body += case(f"{name} with an int exponent", grid_runner(f"f_{name}", n, len(EXPS), "V", "EXP"), [m(t, a, b) for a in V for b in EXPS])
    for name, tpl, m in ROT:
        L.append(f"function f_{name}(a: {t}, e: int): str {{ return `${{{tpl.format(a='a', b='e')}}}` }}")
        body += case(f"{name}", grid_runner(f"f_{name}", n, len(AMTS), "V", "AMT"), [m(t, a, b) for a in V for b in AMTS])
    for name, tpl, m in un(t):
        L.append(f"function f_{name}(a: {t}): str {{ return `${{{tpl.format(a='a')}}}` }}")
        body += case(f"{name}", line_runner(f"f_{name}", n), [m(t, a) for a in V])
    L.append("")
    L.append(f'await describe("{t} integer arithmetic matches the oracle", async () => {{')
    L += body
    L.append("});")
    return L

def casts_file():
    L = header()
    names = list(TYPES)
    for s in names:
        V = cvalues(s)
        L.append(f"const V_{s}: {s}[] = [{', '.join(lit(s, x) for x in V)}];")
        for d in names:
            if s != d:
                L.append(f"function c_{s}_{d}(x: {s}): str {{ return `${{x as {d}}}` }}")
    L.append("")
    L.append('await describe("as between integer widths is exact or IntegerOverflow", async () => {')
    for s in names:
        V = cvalues(s)
        for d in names:
            if s == d:
                continue
            want = [str(x) if inr(d, x) else "IntegerOverflow" for x in V]
            L += case(f"{s} as {d}", line_runner(f"c_{s}_{d}", len(V), f"V_{s}"), want)
    L.append("});")
    return L

def compound_file():
    CO = [('add', '+=', 'add'), ('sub', '-=', 'sub'), ('mul', '*=', 'mul'), ('div', '/=', 'div'), ('rem', '%=', 'rem'), ('pow', '**=', 'pow'),
          ('shl', '<<=', 'shl'), ('shr', '>>=', 'shr'), ('ushr', '>>>=', 'ushr'), ('and', '&=', 'and'), ('or', '|=', 'or'), ('xor', '^=', 'xor')]
    M = {n: m for n, _, m in BIN}
    L = header()
    body = []
    for t in TYPES:
        V = cvalues(t); n = len(V)
        L.append(f"const V_{t}: {t}[] = [{', '.join(lit(t, x) for x in V)}];")
        for nm, sym, base in CO:
            L.append(f"function c_{nm}_{t}(a: {t}, b: {t}): str {{ let x: {t} = a; x {sym} b; return `${{x}}` }}")
            body += case(f"{t} {sym}", grid_runner(f"c_{nm}_{t}", n, n, f"V_{t}", f"V_{t}"), [M[base](t, a, b) for a in V for b in V])
        for nm, expr, d in (('postinc', 'x++', 1), ('preinc', '++x', 1), ('postdec', 'x--', -1), ('predec', '--x', -1)):
            L.append(f"function u_{nm}_{t}(a: {t}): str {{ let x: {t} = a; {expr}; return `${{x}}` }}")
            body += case(f"{t} {expr}", line_runner(f"u_{nm}_{t}", n, f"V_{t}"), [str(a + d) if inr(t, a + d) else "IntegerOverflow" for a in V])
    L.append("")
    L.append('await describe("compound assignment and ++/-- follow the binary operators", async () => {')
    L += body
    L.append("});")
    return L


import sys as _sys
_sys.set_int_max_str_digits(0)

def tlit(x):
    return f"{x}n" if x >= 0 else f"({x}n)"

def expect_lines(title, pairs):
    """pairs: (expression, expected) -> one `it` with one expect per pair."""
    out = [f'    await it("{title}", async () => {{']
    for e, want in pairs:
        out.append(f'        expect(r(() => `${{{e}}}`)).toBe("{want}");')
    out.append("    });")
    return out

BIGS = [0, 1, -1, 2, -2, 3, 7, 10, 255, 256, 2**31 - 1, 2**31, 2**32, 2**53, 2**53 + 1, 2**62, 2**63 - 1, 2**63, -2**63, -2**63 - 1, 2**64 - 1, 2**64, 2**100, -2**100, 10**30, -10**30, 2**127 - 1]

def bigint_file():
    def pw(a, b):
        if b < 0: return "RangeError"
        if abs(a) > 1 and b > 100000: return "RangeError"
        return str(a ** b)
    def dv(f):
        return lambda a, b: "DivisionByZero" if b == 0 else str(f(a, b))
    ops = [("add", "{a} + {b}", lambda a, b: str(a + b)), ("sub", "{a} - {b}", lambda a, b: str(a - b)), ("mul", "{a} * {b}", lambda a, b: str(a * b)),
           ("div", "{a} / {b}", dv(tdiv)), ("rem", "{a} % {b}", dv(trem)),
           ("lt", "{a} < {b}", lambda a, b: str(a < b).lower()), ("le", "{a} <= {b}", lambda a, b: str(a <= b).lower()),
           ("gt", "{a} > {b}", lambda a, b: str(a > b).lower()), ("ge", "{a} >= {b}", lambda a, b: str(a >= b).lower()),
           ("eq", "{a} == {b}", lambda a, b: str(a == b).lower()), ("ne", "{a} != {b}", lambda a, b: str(a != b).lower())]
    V = BIGS; n = len(V)
    L = header()
    L.append(f"const V: bigint[] = [{', '.join(tlit(x) for x in V)}];")
    SH = [0, 1, 2, 7, 31, 32, 63, 64, 65, 100, 200, -1]
    L.append(f"const S: bigint[] = [{', '.join(tlit(x) for x in SH)}];")
    body = []
    for name, tpl, m in ops:
        L.append(f"function f_{name}(a: bigint, b: bigint): str {{ return `${{{tpl.format(a='a', b='b')}}}` }}")
        body += case(name, grid_runner(f"f_{name}", n, n), [m(a, b) for a in V for b in V])
    L.append("function f_pow(a: bigint, b: bigint): str { return `${a ** b}` }")
    body += case("pow", grid_runner("f_pow", n, len(SH), "V", "S"), [pw(a, b) for a in V for b in SH])
    for name, tpl, m in [("neg", "(-{a})", lambda a: str(-a)), ("toStr", "{a}.toString()", lambda a: str(a)),
                         ("toInt", "({a} as int)", lambda a: str(a) if -2**63 <= a < 2**63 else "IntegerOverflow"),
                         ("toU64", "({a} as u64)", lambda a: str(a) if 0 <= a < 2**64 else "IntegerOverflow"),
                         ("toI8", "({a} as i8)", lambda a: str(a) if -128 <= a < 128 else "IntegerOverflow"),
                         ("toU8", "({a} as u8)", lambda a: str(a) if 0 <= a < 256 else "IntegerOverflow"),
                         ("toI32", "({a} as i32)", lambda a: str(a) if -2**31 <= a < 2**31 else "IntegerOverflow"),
                         ("toFloat", "({a} as float)", lambda a: fl(a))]:
        L.append(f"function f_{name}(a: bigint): str {{ return `${{{tpl.format(a='a')}}}` }}")
        body += case(name, line_runner(f"f_{name}", n), [m(a) for a in V])
    L.append("")
    L.append('await describe("bigint arithmetic, comparison and casts match the oracle", async () => {')
    L += body
    L.append("});")
    return L

def loops_file():
    L = header(False)
    cases = []
    def add(name, body, want):
        cases.append((name, body, want))
    def sim_sum(t, n):
        s = 0; i = 0
        while i < n:
            s += i
            if not inr(t, s): return "IntegerOverflow"
            i += 1
        return str(s)
    for t in ["i8", "i16", "i32", "u8", "u16", "u32"]:
        lo, hi = rng(t)
        for n in sorted({10, 100, 127, 128, 200, 255, 256, 300, 1000, 30000, 32767, 32768, 65535}):
            if n > hi: continue
            add(f"sum {t} below {n}", f"let s: {t} = 0; for (let i: {t} = 0; i < {n}; i++) {{ s += i }} return `${{s}}`", sim_sum(t, n))
    for t in ["i8", "u8", "i16", "u16", "i32", "u32"]:
        lo, hi = rng(t)
        for n in sorted({1, 2, 10, 100, 255}):
            if n > hi: continue
            add(f"wide sum {t} below {n}", f"let s: int = 0; for (let i: {t} = 0; i < {n}; i++) {{ s += i as int }} return `${{s}}`", str(sum(range(n))))
    for t in TYPES:
        lo, hi = rng(t)
        for m in (2, 3, 5, 7, 10):
            p = 1; steps = 0; res = "none"
            while True:
                p *= m; steps += 1
                if not inr(t, p): res = f"IntegerOverflow@{steps}"; break
                if steps > 200: break
            add(f"grow {t} by {m}", f"let p: {t} = 1; let steps = 0; try {{ while (steps < 200) {{ p *= {m}; steps++ }} }} catch(e) {{ return `${{e.name}}@${{steps + 1}}` }} return \"none\"", res)
    for t in ["u8", "u16", "u32", "u64"]:
        for start in (0, 1, 2, 5, 10, 50, 100):
            add(f"unsigned countdown {t} from {start}", f"let c = 0; try {{ for (let i: {t} = {start}; i >= 0; i--) {{ c++ }} }} catch(e) {{ return `${{e.name}}@${{c}}` }} return \"none\"", f"IntegerOverflow@{start + 1}")
    for t in ["i8", "i16", "i32", "int"]:
        for start in (0, 1, 2, 5, 10, 100):
            add(f"signed countdown {t} from {start}", f"let c = 0; for (let i: {t} = {start}; i >= 0; i--) {{ c++ }} return `${{c}}`", str(start + 1))
    for t in ["i8", "u8", "i16", "u16"]:
        lo, hi = rng(t)
        add(f"count up to {t} max inclusive", f"let c = 0; try {{ for (let i: {t} = {hi - 3}; i <= {hi}; i++) {{ c++ }} }} catch(e) {{ return `${{e.name}}@${{c}}` }} return `${{c}}`", "IntegerOverflow@4")
        add(f"count up to {t} max exclusive", f"let c = 0; for (let i: {t} = {hi - 3}; i < {hi}; i++) {{ c++ }} return `${{c}}`", "3")
        if lo < 0:
            add(f"count down to {t} min inclusive", f"let c = 0; try {{ for (let i: {t} = {lo + 3}; i >= {lo}; i--) {{ c++ }} }} catch(e) {{ return `${{e.name}}@${{c}}` }} return `${{c}}`", "IntegerOverflow@4")
    for t in TYPES:
        lo, hi = rng(t)
        add(f"halve {t} max", f"let x: {t} = {hi}; let n = 0; while (x > 0) {{ x = x / 2; n++ }} return `${{n}}`", str(hi.bit_length()))
        add(f"shift {t} max down", f"let x: {t} = {hi}; let n = 0; while (x != 0) {{ x = x >> 1; n++ }} return `${{n}}`", str(hi.bit_length()))
        add(f"popcount {t} max", f"let x: {t} = {hi}; let n = 0; while (x != 0) {{ n += (x & 1) as int; x = x >> 1 }} return `${{n}}`", str(bin(hi).count('1')))
        a, b, steps, res = 0, 1, 0, "none"
        while steps < 200:
            c = a + b
            if not inr(t, c): res = f"IntegerOverflow@{steps + 1}"; break
            a, b, steps = b, c, steps + 1
        add(f"fibonacci {t}", f"let a: {t} = 0; let b: {t} = 1; let steps = 0; try {{ while (steps < 200) {{ const c: {t} = a + b; a = b; b = c; steps++ }} }} catch(e) {{ return `${{e.name}}@${{steps + 1}}` }} return \"none\"", res)
        f, n, res = 1, 1, "none"
        while n < 100:
            n += 1; f *= n
            if not inr(t, f): res = f"IntegerOverflow@{n}"; break
        add(f"factorial {t}", f"let f: {t} = 1; let n = 1; try {{ while (n < 100) {{ n++; f *= n as {t} }} }} catch(e) {{ return `${{e.name}}@${{n}}` }} return \"none\"", res)
    for k, (name, body, want) in enumerate(cases):
        L.append(f"function L{k}(): str {{ {body} }}")
    L.append("")
    L.append('await describe("integer loops overflow exactly where the oracle says", async () => {')
    L.append('    await it("every loop", async () => {')
    L.append("        const got: str[] = [];")
    for k in range(len(cases)):
        L.append(f"        got.push(r(L{k}));")
    names = ",".join(c[0] for c in cases)
    L.append(f'        const names = "{names}".split(",");')
    L.append(f'        const want = "{",".join(c[2] for c in cases)}".split(",");')
    L.append('        let bad = "";')
    L.append("        for (let k = 0; k < want.length; k++) {")
    L.append("            if (got[k] != want[k]) {")
    L.append("                bad += `${names[k]}: got ${got[k]} want ${want[k]}; `")
    L.append("            }")
    L.append("        }")
    L.append('        expect(bad).toBe("");')
    L.append("    });")
    L.append("});")
    return L


INT_MIN, INT_MAX = -2**63, 2**63 - 1
BS = chr(92)

def jstr(text):
    out = '"'
    for ch in text:
        o = ord(ch)
        if ch == '"': out += BS + '"'
        elif ch == BS: out += BS + BS
        elif o < 32 or o > 126: out += BS + "u{%x}" % o
        else: out += ch
    return out + '"'

def literals_file():
    L = header(False)
    body = []
    # literal forms
    lits = [("0", 0), ("1", 1), ("42", 42), ("1_000", 1000), ("1_0_0", 100), ("0x0", 0), ("0xff", 255), ("0xFF", 255), ("0XfF", 255),
            ("0x7fffffffffffffff", INT_MAX), ("0b0", 0), ("0b1111", 15), ("0B101", 5), ("0b1_0", 2), ("0o0", 0), ("0o17", 15), ("0O777", 511),
            ("0o7_7", 63), ("9223372036854775807", INT_MAX), ("0x1_0", 16), ("007", 7), ("00", 0), ("-0", 0), ("-1", -1),
            ("-9223372036854775807", -INT_MAX), ("-9223372036854775808", INT_MIN), ("-(9223372036854775807)", -INT_MAX), ("- 1", -1),
            ("+1", 1), ("+ +1", 1), ("-+1", -1), ("+-1", -1), ("-(-1)", 1), ("~0", -1), ("~-1", 0), ("~1", -2), ("- -1", 1),
            ("-0x10", -16), ("-0b11", -3), ("-0o10", -8)]
    body += expect_lines("integer literal forms", [(e, str(v)) for e, v in lits])
    # typed literals
    typed = []
    for t, (lo, hi) in [(t, rng(t)) for t in TYPES]:
        for v in (lo, hi, 0, 1):
            typed.append((f"(() => {{ const x: {t} = {v}; return x }})()", str(v)))
    body += expect_lines("typed literals reach the exact bounds", typed)
    # precedence
    prec = [("1 + 2 * 3", 7), ("(1 + 2) * 3", 9), ("10 - 3 - 2", 5), ("2 ** 3 ** 2", 512), ("(2 ** 3) ** 2", 64), ("(-2) ** 2", 4), ("100 / 10 / 5", 2),
            ("100 / (10 / 5)", 50), ("7 % 4 % 2", 1), ("1 + 2 << 3", 24), ("1 << 2 + 3", 32), ("8 >> 1 + 1", 2), ("6 & 3 | 8", 10), ("6 | 3 & 8", 6),
            ("6 ^ 3 & 2", 4), ("1 | 2 ^ 3", 1), ("(5 & 3) == 1", "true"), ("1 < 2 == true", "true"), ("2 * 3 % 4", 2), ("2 + 3 % 4", 5), ("-3 % 5", -3),
            ("(-3) % 5", -3), ("-(3 % 5)", -3), ("10 - -3", 13), ("10 - - 3", 13), ("1 - ~2", 4), ("~1 + 1", -1), ("~(1 + 1)", -3), ("1 << 1 << 1", 4),
            ("256 >> 1 >> 1", 64), ("256 >>> 1 >>> 1", 64), ("3 & 5 ^ 6", 7), ("1 + 1 == 2 && 2 + 2 == 4", "true"), ("1 + 1 < 3 == true", "true"),
            ("0xff & 0x0f", 15), ("0xf0 | 0x0f", 255), ("0xff ^ 0x0f", 240), ("2 * -3", -6), ("-2 * -3", 6), ("7 / 2 * 2", 6), ("7 * 2 / 2", 7),
            ("2 ** 0", 1), ("0 ** 0", 1), ("(2 + 3) ** 2", 25), ("2 ** (1 + 1)", 4), ("8 / 2 ** 2", 2), ("-8 / 2 ** 2", -2), ("1 + 2 + 3 + 4 + 5", 15),
            ("100 - 10 * 5 / 2", 75), ("17 % 5 * 2", 4), ("17 % (5 * 2)", 7), ("(1 << 62) + ((1 << 62) - 1)", INT_MAX), ("(1 << 62) + (1 << 62)", "IntegerOverflow"), ("3037000499 * 3037000499", 3037000499 * 3037000499)]
    body += expect_lines("operator precedence and associativity", [(e, str(v)) for e, v in prec])
    # float -> int
    f2i = [("0.0", 0), ("-0.0", 0), ("0.5", 0), ("-0.5", 0), ("0.999999", 0), ("-0.999999", 0), ("1.0", 1), ("1.5", 1), ("-1.5", -1), ("2.5", 2), ("-2.5", -2),
           ("2.9999999999999996", 2), ("123456.789", 123456), ("-123456.789", -123456), ("4294967295.9", 4294967295), ("1e15", 10**15), ("1e18", 10**18),
           ("9007199254740992.0", 2**53), ("9223372036854774784.0", 9223372036854774784), ("-9223372036854775808.0", INT_MIN), ("5e-324", 0), ("-5e-324", 0),
           ("9223372036854775808.0", "IntegerOverflow"), ("-9223372036854777856.0", "IntegerOverflow"), ("1e19", "IntegerOverflow"), ("-1e19", "IntegerOverflow"),
           ("1e300", "IntegerOverflow"), ("1.7976931348623157e308", "IntegerOverflow"), ("(0.0 / 0.0)", "IntegerOverflow"), ("(1.0 / 0.0)", "IntegerOverflow"), ("(-1.0 / 0.0)", "IntegerOverflow")]
    pairs = [(f"({e}) as int", str(v)) for e, v in f2i]
    for e, v, t in [("127.9", 127, "i8"), ("128.0", "IntegerOverflow", "i8"), ("-128.9", -128, "i8"), ("-129.0", "IntegerOverflow", "i8"), ("255.9", 255, "u8"),
                    ("256.0", "IntegerOverflow", "u8"), ("-0.9", 0, "u8"), ("-1.0", "IntegerOverflow", "u8"), ("65535.5", 65535, "u16"), ("65536.0", "IntegerOverflow", "u16"),
                    ("4294967295.5", 4294967295, "u32"), ("4294967296.0", "IntegerOverflow", "u32"), ("2147483647.9", 2147483647, "i32"), ("-2147483648.9", -2147483648, "i32"),
                    ("2147483648.0", "IntegerOverflow", "i32"), ("18446744073709549568.0", 18446744073709549568, "u64"), ("18446744073709551616.0", "IntegerOverflow", "u64"),
                    ("-1.0", "IntegerOverflow", "u64"), ("32767.9", 32767, "i16"), ("32768.0", "IntegerOverflow", "i16")]:
        pairs.append((f"({e}) as {t}", str(v)))
    body += expect_lines("float to integer casts truncate and refuse the unrepresentable", pairs)
    f2 = []
    for v in [0, 1, -1, 2**24, 2**24 + 1, 2**53, 2**53 + 1, 2**53 + 2, 2**62, 2**63 - 1, -2**63, 123456789012345678, -123456789012345678, 3, 10, 999999999999999999]:
        e = f"{v}" if v >= 0 else f"({v})"
        if v == -2**63: e = "int.MIN_VALUE"
        f2.append((f"{e} as float", fl(v)))
    body += expect_lines("integer to float casts round to nearest", f2)
    # safe integer
    safe = [(f"int.isSafeInteger({e})", str(abs(v) <= 2**53 - 1).lower()) for e, v in
            [("0", 0), ("1", 1), ("-1", -1), ("9007199254740991", 2**53 - 1), ("(-9007199254740991)", -(2**53 - 1)), ("9007199254740992", 2**53), ("(-9007199254740992)", -2**53),
             ("9007199254740993", 2**53 + 1), ("int.MAX_VALUE", INT_MAX), ("int.MIN_VALUE", INT_MIN), ("4294967296", 2**32), ("1152921504606846976", 2**60)]]
    body += expect_lines("isSafeInteger is exactly the range a float holds without rounding", safe)
    L.append("")
    L.append('await describe("integer literals, precedence and float conversions", async () => {')
    L += body
    L.append("});")
    return L

def parse_file():
    def strs(t):
        lo, hi = rng(t)
        return [str(lo), str(hi), str(lo - 1), str(hi + 1), "0", "-0", "+0", "1", "-1", "+1", "00", "007", "-007", "+007", "", " ", "-", "+", "--1", "+-1", "-+1",
                "1 2", "1.0", "1.", "1e2", "0x1f", "0b1", "0o7", "1_000", "1,000", "١٢", "１２", "٣", "9" * 30, "-" + "9" * 30, " 5", "5 ", chr(9) + "5", "5" + chr(9),
                chr(10) + "5", "5" + chr(10), chr(13) + chr(10) + "5" + chr(13) + chr(10), chr(0x200b) + "5", "5" + chr(0x200b), "NaN", "Infinity", "null", "true",
                "−5", "5-", "(5)", "5a", "a5", "0 0", "1/2", "٥", "-0001", "+0001", str(hi // 2), str(lo // 2), str(hi - 1), str(lo + 1), "1" + "0" * 18,
                "0" * 40 + "1", "-" + "0" * 40 + "1", "12345"]
    def model(t, text):
        lo, hi = rng(t)
        w = text.strip(" " + chr(9) + chr(10) + chr(13))
        body = w[1:] if w[:1] in "+-" else w
        if not body or not all(c in "0123456789" for c in body): return "ParseError"
        v = int(w)
        if v == 0 and w.startswith("-") and lo == 0: return "ParseError"
        return str(v) if lo <= v <= hi else "ParseError"
    L = header()
    body = []
    for t in TYPES:
        S = strs(t)
        arr = ", ".join(jstr(x) for x in S)
        L.append(f"const S_{t}: str[] = [{arr}];")
        L.append(f"function p_{t}(s: str): str {{ return `${{{t}.parse(s)}}` }}")
        L.append(f"function q_{t}(s: str): str {{ return `${{{t}.tryParse(s)}}` }}")
        want = [model(t, x) for x in S]
        body += case(f"{t}.parse", line_runner(f"p_{t}", len(S), f"S_{t}"), want)
        body += case(f"{t}.tryParse", line_runner(f"q_{t}", len(S), f"S_{t}"), ["null" if w == "ParseError" else w for w in want])
    L.append("")
    L.append('await describe("parse and tryParse accept exactly an optionally signed run of ASCII digits", async () => {')
    L += body
    L.append("});")
    return L

def containers_file():
    L = header()
    keys = [2**53, 2**53 + 1, 2**53 + 2, 2**53 + 3, 2**54 + 1, 2**60, 2**60 + 1, 2**62 + 1, 2**63 - 2, 2**63 - 1, -2**53, -2**53 - 1, -2**53 - 2, -2**60 - 1, -2**63 + 1, -2**63, 1, 2, 3, 0, -1]
    klit = lambda x: "int.MIN_VALUE" if x == -2**63 else (f"({x})" if x < 0 else str(x))
    L.append(f"const K: int[] = [{', '.join(klit(x) for x in keys)}];")
    L.append("const UK: u64[] = [9007199254740992, 9007199254740993, 9007199254740994, 18446744073709551615, 18446744073709551614, 18446744073709551613, 9223372036854775808, 9223372036854775809, 0, 1];")
    L.append("function setHas(m: int, probe: int): str { const s = new Set<int>(); for (let i = 0; i < m; i++) { s.add(K[i]) } return `${s.size}${s.has(K[probe])}` }")
    L.append("function mapGet(m: int, probe: int): str { const d = new Map<int, int>(); for (let i = 0; i < m; i++) { d.set(K[i], i) } return `${d.size};${d.get(K[probe])}` }")
    L.append("function uSetHas(m: int, probe: int): str { const s = new Set<u64>(); for (let i = 0; i < m; i++) { s.add(UK[i]) } return `${s.size}${s.has(UK[probe])}` }")
    L.append("function uMapGet(m: int, probe: int): str { const d = new Map<u64, int>(); for (let i = 0; i < m; i++) { d.set(UK[i], i) } return `${d.size};${d.get(UK[probe])}` }")
    n = len(keys); un = 10
    body = []
    body += case("a Set keeps neighbouring ints apart", ["for (let m = 1; m <= " + str(n) + "; m++) {", f"    for (let p = 0; p < {n}; p++) {{", "        got.push(r(() => setHas(m, p)));", "    }", "}"],
                 [f"{m}{'true' if p < m else 'false'}" for m in range(1, n + 1) for p in range(n)])
    body += case("a Map keeps neighbouring ints apart", ["for (let m = 1; m <= " + str(n) + "; m++) {", f"    for (let p = 0; p < {n}; p++) {{", "        got.push(r(() => mapGet(m, p)));", "    }", "}"],
                 [f"{m};{p if p < m else chr(110)+chr(117)+chr(108)+chr(108)}" for m in range(1, n + 1) for p in range(n)])
    body += case("a Set keeps neighbouring u64 apart", ["for (let m = 1; m <= " + str(un) + "; m++) {", f"    for (let p = 0; p < {un}; p++) {{", "        got.push(r(() => uSetHas(m, p)));", "    }", "}"],
                 [f"{m}{'true' if p < m else 'false'}" for m in range(1, un + 1) for p in range(un)])
    body += case("a Map keeps neighbouring u64 apart", ["for (let m = 1; m <= " + str(un) + "; m++) {", f"    for (let p = 0; p < {un}; p++) {{", "        got.push(r(() => uMapGet(m, p)));", "    }", "}"],
                 [f"{m};{p if p < m else chr(110)+chr(117)+chr(108)+chr(108)}" for m in range(1, un + 1) for p in range(un)])
    # ranges
    ends = [INT_MIN, INT_MIN + 1, -3, -1, 0, 1, 5, INT_MAX - 2, INT_MAX - 1, INT_MAX]
    elit = lambda x: "MINV" if x == INT_MIN else ("MAXV" if x == INT_MAX else (f"({x})" if x < 0 else str(x)))
    L.append("const MINV: int = int.MIN_VALUE;")
    L.append("const MAXV: int = int.MAX_VALUE;")
    L.append(f"const E: int[] = [{', '.join(elit(x) for x in ends)}];")
    def rlen(a, b, inc):
        n = max(0, b - a) + (1 if inc and b >= a else 0)
        return str(n) if n <= INT_MAX else "IntegerOverflow"
    L.append("function lenEx(a: int, b: int): str { return `${(a..b).length}` }")
    L.append("function lenIn(a: int, b: int): str { return `${(a..=b).length}` }")
    L.append("function hasEx(a: int, b: int): str { return `${(a..b).contains(0)}${(a..b).contains(a)}${(a..b).contains(b)}` }")
    L.append("function hasIn(a: int, b: int): str { return `${(a..=b).contains(0)}${(a..=b).contains(a)}${(a..=b).contains(b)}` }")
    L.append("function walk(a: int, b: int, inclusive: bool): str { let c = 0; if (inclusive) { for (const _ in a..=b) { c++; if (c > 5) { break } } } else { for (const _ in a..b) { c++; if (c > 5) { break } } } return `${c}` }")
    e = len(ends)
    body += case("exclusive range length", grid_runner("lenEx", e, e, "E", "E"), [rlen(a, b, False) for a in ends for b in ends])
    body += case("inclusive range length", grid_runner("lenIn", e, e, "E", "E"), [rlen(a, b, True) for a in ends for b in ends])
    def cont(a, b, inc, x):
        return str(a <= x < b or (inc and x == b and a <= b)).lower()
    body += case("exclusive range contains", grid_runner("hasEx", e, e, "E", "E"), ["".join(cont(a, b, False, x) for x in (0, a, b)) for a in ends for b in ends])
    body += case("inclusive range contains", grid_runner("hasIn", e, e, "E", "E"), ["".join(cont(a, b, True, x) for x in (0, a, b)) for a in ends for b in ends])
    def walkn(a, b, inc):
        n = max(0, b - a) + (1 if inc and b >= a else 0)
        return str(min(n, 6))
    L.append("function walkEx(a: int, b: int): str { return walk(a, b, false) }")
    L.append("function walkIn(a: int, b: int): str { return walk(a, b, true) }")
    body += case("walking an exclusive range stops at its end", grid_runner("walkEx", e, e, "E", "E"), [walkn(a, b, False) for a in ends for b in ends])
    body += case("walking an inclusive range ends at the maximum without wrapping", grid_runner("walkIn", e, e, "E", "E"), [walkn(a, b, True) for a in ends for b in ends])
    # match on negative integers
    for t in ["i8", "i16", "i32", "int"]:
        lo, hi = rng(t)
        negs = [x for x in (lo, lo + 1, lo // 2, -100, -10, -3, -2, -1) if lo <= x]
        negs = sorted(set(negs))
        arms = ", ".join(f"{x} => \"n{k}\"" for k, x in enumerate(negs))
        L.append(f"function m_{t}(x: {t}): str {{ return match (x) {{ {arms}, 0 => \"zero\", _ => \"other\" }} }}")
        probes = negs + [0, 1, hi, lo + 5 if lo + 5 not in negs else lo + 6]
        L.append(f"const MP_{t}: {t}[] = [{', '.join(lit(t, x) for x in probes)}];")
        want = []
        for x in probes:
            if x in negs: want.append(f"n{negs.index(x)}")
            elif x == 0: want.append("zero")
            else: want.append("other")
        body += case(f"match on negative {t} literals", line_runner(f"m_{t}", len(probes), f"MP_{t}"), want)
    L.append(f"function mf(x: float): str {{ return match (x) {{ -1.5 => \"a\", -0.25 => \"b\", 2.5 => \"c\", _ => \"o\" }} }}")
    L.append("const MPF: float[] = [-1.5, -0.25, 2.5, 0.0, 1.5, -2.5];")
    body += case("match on negative float literals", line_runner("mf", 6, "MPF"), ["a", "b", "c", "o", "o", "o"])
    L.append(f"function mb(x: bigint): str {{ return match (x) {{ -5n => \"a\", -100000000000000000000n => \"b\", 7n => \"c\", _ => \"o\" }} }}")
    L.append("const MPB: bigint[] = [-5n, (-100000000000000000000n), 7n, 0n, 5n];")
    body += case("match on negative bigint literals", line_runner("mb", 5, "MPB"), ["a", "b", "c", "o", "o"])
    L.append("")
    L.append('await describe("integer keys, ranges and patterns at the edges of the range", async () => {')
    L += body
    L.append("});")
    return L


def error_fixtures():
    """Compile-time integer errors: (file stem, expected code, source)."""
    F = []
    def add(stem, code, src): F.append((stem, code, src))
    for k, e in enumerate(["9223372036854775808", "0x8000000000000000", "99999999999999999999", "0xffffffffffffffff", "0b" + "1" * 64, "0o1777777777777777777777"]):
        add(f"literal-too-big-{k}", "VN3021", f"print({e})")
    for k, e in enumerate(["1__0", "1_", "0x", "0b2", "0o8", "0b", "0o", "0xg", "1_000_", "0x_1"]):
        add(f"literal-malformed-{k}", "VN1002", f"print({e})")
    add("double-minus", "VN2007,VN3005", "print(--1)")
    add("sign-before-power", "VN2007", "print(-2 ** 2)")
    for t in TYPES:
        lo, hi = rng(t)
        big = hi + 1
        wide = TYPES[t][0] == 64
        add(f"typed-{t}-above-max", "VN3021" if wide else "VN3001", f"const x: {t} = {big}")
        if lo < 0:
            add(f"typed-{t}-below-min", "VN3021" if wide else "VN3001", f"const x: {t} = {lo - 1}")
        else:
            add(f"typed-{t}-negative", "VN3001", f"const x: {t} = -1")
    for k, e in enumerate(["9223372036854775807 + 1", "0 - 9223372036854775807 - 2", "-9223372036854775807 - 2", "3037000500 * 3037000500", "2 ** 63",
                           "9223372036854775807 * 2", "9223372036854775807 - -1", "-9223372036854775807 - 1 - 1", "-(-9223372036854775807 - 1)"]):
        add(f"constant-overflow-{k}", "VN3021", f"print({e})")
    for k, e in enumerate(["1 << 64", "1 << -1", "1 / 0", "1 % 0", "5 >> 64", "5 >>> 100"]):
        add(f"constant-fault-{k}", "VN3042", f"print({e})")
    names = list(TYPES) + ["float", "bigint"]
    def val(t): return "1n" if t == "bigint" else ("1.0" if t == "float" else "1")
    for a_, b_ in [("i8", "int"), ("int", "i8"), ("u8", "i8"), ("i8", "u8"), ("u32", "int"), ("int", "u64"), ("u64", "u32"), ("i16", "i32"), ("int", "float"), ("float", "int"),
                   ("int", "bigint"), ("bigint", "int"), ("u8", "float"), ("bigint", "float"), ("i32", "u32"), ("u16", "u8")]:
        add(f"mixed-{a_}-{b_}", "VN3010", f"const a: {a_} = {val(a_)}{NL}const b: {b_} = {val(b_)}{NL}print(a + b)")
    for k, e in enumerate(["a & a", "a | a", "a ^ a", "~a", "a << 1n", "a >> 1n", "a >>> 1n"]):
        add(f"bigint-no-bit-ops-{k}", "VN3010", f"const a: bigint = 1n{NL}print({e})")
    for t in ["u8", "u16", "u32", "u64"]:
        add(f"unsigned-negation-{t}", "VN3010", f"const a: {t} = 1{NL}print(-a)")
    add("int-equals-float", "VN3010", f"const a: int = 1{NL}const b: float = 1.0{NL}print(a == b)")
    add("int-less-than-float", "VN3010", f"const a: int = 1{NL}const b: float = 1.5{NL}print(a < b)")
    add("logical-not-of-int", "VN3027", "print(!0)")
    return F

def write_error_fixtures():
    d = os.path.join(OUT, "errors")
    for stem, code, src in error_fixtures():
        header = NL.join(f"// expect: error[{c}]" for c in code.split(","))
        with open(os.path.join(d, f"int-audit-{stem}.vn"), "w", encoding="utf-8", newline=NL) as f:
            f.write(header + NL + src + NL)

if __name__ == "__main__":
    for t in TYPES:
        write(f"int-audit-{t}.test.vn", width_file(t))
    write("int-audit-casts.test.vn", casts_file())
    write("int-audit-compound.test.vn", compound_file())
    write("int-audit-bigint.test.vn", bigint_file())
    write("int-audit-loops.test.vn", loops_file())
    write("int-audit-literals.test.vn", literals_file())
    write("int-audit-parse.test.vn", parse_file())
    write("int-audit-containers.test.vn", containers_file())
    write_error_fixtures()
    print("generated")
