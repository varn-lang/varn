import random,struct,math
random.seed(11)
def f(b): return struct.unpack('<d',struct.pack('<q',b))[0]
def bitsof(x):
    if x!=x: return 'NaN'
    return struct.unpack('<q',struct.pack('<d',x))[0]
base=[0.0,-0.0,1.0,-1.0,0.5,2.5,-2.5,0.1,0.2,0.3,1e308,-1e308,5e-324,1e-310,float('inf'),float('-inf'),float('nan'),3.0,7.0,1e16,9007199254740993.0,123456.789,-0.5,1.5]
for _ in range(20): base.append(random.uniform(-1e3,1e3))
for _ in range(10): base.append(struct.unpack('<d',struct.pack('<Q',random.getrandbits(64)))[0])
base=[x for x in base]
B=[bitsof(x) if x==x else 0x7ff8000000000000 for x in base]
B=[b if b!='NaN' else 0 for b in B]
n=len(base)
lines=["function t(f: () => str): str { try { return f(); } catch (e) { return e.name; } }",
"function bits(x: float): str { return x.isNaN() ? \"NaN\" : x.toBits().toString(); }",
"const fs: float[] = ["+",".join(str(B[i]) for i in range(n))+"].map((b) => float.fromBits(b));"]
exp=[]
def fm(a,b):
    try: return math.fmod(a,b)
    except ValueError: return float('nan')
def dv(a,b):
    if b==0:
        if a!=a or a==0: return float('nan')
        sign=math.copysign(1,a)*math.copysign(1,b)
        return float('inf')*sign
    return a/b
for i in range(n):
    for j in range(n):
        a,b=base[i],base[j]
        for op,fn in (('+',lambda a,b:a+b),('-',lambda a,b:a-b),('*',lambda a,b:a*b),('/',dv),('%',fm)):
            lines.append(f'print(t(() => bits(fs[{i}] {op} fs[{j}])));')
            r=fn(a,b); exp.append(str(bitsof(r)))
        for op,fn in (('<',lambda a,b:a<b),('<=',lambda a,b:a<=b),('==',lambda a,b:a==b),('!=',lambda a,b:a!=b)):
            lines.append(f'print(t(() => (fs[{i}] {op} fs[{j}]) ? "t" : "f"));'); exp.append('t' if fn(a,b) else 'f')
open('floats.vn','w').write('\n'.join(lines)+'\n'); open('floats.exp','w').write('\n'.join(exp)+'\n'); print(len(exp))
