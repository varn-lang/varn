import struct,math,random
random.seed(21)
def f32(x):
    try: return struct.unpack('<f',struct.pack('<f',x))[0]
    except OverflowError: return math.copysign(float('inf'),x)
def sh32(r):
    if r!=r: return 'NaN'
    if abs(r)==float('inf'): return 'Infinity' if r>0 else '-Infinity'
    for p in range(1,10):
        t='%.*e'%(p-1,r)
        if f32(float(t))==r: break
    m,e=t.split('e'); digits=m.replace('-','').replace('.','').rstrip('0') or '0'
    return ('-' if math.copysign(1,r)<0 else '')+digits+'|'+str(int(e))
base=[0.0,-0.0,1.0,0.1,0.2,0.3,16777216.0,3.4028235e38,1e-45,1.5,-2.75,1e10,7.0,3.0]+[random.uniform(-1e3,1e3) for _ in range(12)]
base=[f32(x) for x in base]
def lit(x):
    for p in range(1,10):
        t='%.*e'%(p-1,x)
        if f32(float(t))==x:
            from decimal import Decimal
            r=format(Decimal(t),'f')
            return r if '.' in r else r+'.0'
    return repr(x)
L=["function t(f: () => str): str { try { return f(); } catch (e) { return e.name; } }","const fs: f32[] = ["+",".join(lit(x) for x in base)+"];"]
E=[]
def dv(a,b):
    if b==0:
        if a!=a or a==0: return float('nan')
        return float('inf')*math.copysign(1,a)*math.copysign(1,b)
    return a/b
for i,a in enumerate(base):
    for j,b in enumerate(base):
        for op,fn in (('+',lambda a,b:a+b),('-',lambda a,b:a-b),('*',lambda a,b:a*b),('/',dv)):
            L.append(f'print(t(() => (fs[{i}] {op} fs[{j}]).toString()));'); E.append(sh32(f32(fn(a,b))))
        L.append(f'print(t(() => (fs[{i}] < fs[{j}]) ? "t" : "f"));'); E.append('t' if a<b else 'f')
open('f32.vn','w').write('\n'.join(L)+'\n'); open('f32.exp','w').write('\n'.join(E)+'\n'); print(len(E))
