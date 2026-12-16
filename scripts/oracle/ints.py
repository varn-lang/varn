import itertools,sys
T={'i8':(-128,127),'i16':(-32768,32767),'i32':(-2**31,2**31-1),'int':(-2**63,2**63-1),
   'u8':(0,255),'u16':(0,65535),'u32':(0,2**32-1),'u64':(0,2**64-1)}
def vals(lo,hi):
    s={lo,lo+1,-1,0,1,2,3,7,hi-1,hi,hi//2,lo//2+1,100,-100}
    return sorted(v for v in s if lo<=v<=hi)
def tdiv(a,b):
    q=abs(a)//abs(b); return q if (a<0)==(b<0) else -q
def tmod(a,b): return a-b*tdiv(a,b)
ops={'+':lambda a,b:a+b,'-':lambda a,b:a-b,'*':lambda a,b:a*b,
 '/':lambda a,b:'DivisionByZero' if b==0 else tdiv(a,b),
 '%':lambda a,b:'DivisionByZero' if b==0 else tmod(a,b),
 '&':lambda a,b:a&b,'|':lambda a,b:a|b,'^':lambda a,b:a^b}
exp=[];out=[]
out.append('function t(f: () => str): str { try { return f(); } catch (e) { return e.name; } }')
n=0
for ty,(lo,hi) in T.items():
    vs=vals(lo,hi)
    lit=lambda v:f"({v})" if v>=0 else f"({v})"
    out.append(f"const a_{ty}: {ty}[] = [{', '.join(str(v) for v in vs)}];")
    out.append(f"function g_{ty}(): void {{")
    for i,a in enumerate(vs):
        for j,b in enumerate(vs):
            for op,f in ops.items():
                r=f(a,b)
                if isinstance(r,int) and not lo<=r<=hi: r='IntegerOverflow'
                out.append(f'  print(t(() => (a_{ty}[{i}] {op} a_{ty}[{j}]).toString()));')
                exp.append(str(r))
            for op,f in (('<',lambda a,b:a<b),('==',lambda a,b:a==b),('>=',lambda a,b:a>=b)):
                out.append(f'  print(t(() => (a_{ty}[{i}] {op} a_{ty}[{j}]) ? "t" : "f"));')
                exp.append('t' if f(a,b) else 'f')
        if lo==0: continue
        r=-a
        if not lo<=r<=hi: r='IntegerOverflow'
        out.append(f'  print(t(() => (-a_{ty}[{i}]).toString()));'); exp.append(str(r))
    out.append("}")
    out.append(f"g_{ty}();")
open('ints.vn','w').write('\n'.join(out)+'\n'); open('ints.exp','w').write('\n'.join(exp)+'\n')
print(len(exp))
