import random,math
random.seed(9)
def rb():
    v=random.getrandbits(random.choice([1,8,31,63,64,65,128,300]))
    return -v if random.random()<.45 else v
vals=[0,1,-1,2**63,-2**63,2**63-1,2**64,10**30,-10**30]+[rb() for _ in range(40)]
def tdiv(a,b):
    q=abs(a)//abs(b); return q if (a<0)==(b<0) else -q
L=["function t(f: () => str): str { try { return f(); } catch (e) { return e.name; } }","const bs: bigint[] = ["+",".join(f'bigint.parse("{v}")' for v in vals)+"];"]
E=[]
for i,a in enumerate(vals):
    for j,b in enumerate(vals):
        if random.random()>.3 and not(i<9 and j<9): continue
        for op in '+-*/%':
            L.append(f'print(t(() => (bs[{i}] {op} bs[{j}]).toString()));')
            if op in '/%' and b==0: E.append('DivisionByZero')
            else: E.append(str({'+':a+b,'-':a-b,'*':a*b,'/':None if b==0 else tdiv(a,b),'%':None if b==0 else a-b*tdiv(a,b)}[op]))
        for op,f in (('<',a<b),('==',a==b),('>=',a>=b)):
            L.append(f'print(t(() => (bs[{i}] {op} bs[{j}]) ? "t" : "f"));'); E.append('t' if f else 'f')
    L.append(f'print(t(() => bs[{i}].toFloat().toString()));')
    try: E.append(repr(float(a)).replace('e+','e'))
    except OverflowError: E.append('Infinity')
    L.append(f'print(t(() => bs[{i}].toInt().toString()));'); E.append(str(a) if -2**63<=a<2**63 else 'IntegerOverflow')
    L.append(f'print(t(() => (-bs[{i}]).toString()));'); E.append(str(-a))
for e in range(0,9):
    L.append(f'print(t(() => (bs[{9+e}] ** 3).toString()));'); E.append(str(vals[9+e]**3))
open('bigint.vn','w').write('\n'.join(L)+'\n'); open('bigint.exp','w').write('\n'.join(E)+'\n'); print(len(E))
