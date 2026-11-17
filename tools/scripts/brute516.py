import struct
import sys
d=open(sys.argv[1],'rb').read()  # usage: brute516.py <world.dmb>
N=48783
start=0x7c22
print('file size', len(d))

def try_layout(P, variant):
    p=start
    for i in range(N):
        if p+ 4 > len(d): return None
        name=struct.unpack_from('<I',d,p)[0]
        parent=struct.unpack_from('<I',d,p+4)[0]
        if parent!=0xFFFFFFFF and parent>=N: return None
        if name>= (1<<21): return None
        if variant==0:
            t=d[p+P]
            if t not in (0,1): return None
            q=p+P+1+24*t
            c=d[q]
            if c not in (0,1): return None
            p=q+1+80*c
        elif variant==1:
            t=d[p+P]
            if t not in (0,1): return None
            p=p+P+1+24*t
        elif variant==2:
            c=d[p+P]
            if c not in (0,1): return None
            p=p+P+1+80*c
    return p

for variant in (0,1,2):
    hits=[]
    for P in range(60,160):
        r=try_layout(P,variant)
        if r is not None:
            hits.append((P,hex(r),r))
    print('variant',variant,'hits:',hits[:10], 'count',len(hits))
