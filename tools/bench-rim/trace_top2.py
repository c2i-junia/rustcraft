# trace_top2.py TRACE T0 T1 [N]: per-thread-group aggregation. Spans are attributed to the
# "app" they ran under: client main app, client render app, or server app (by root span of the
# thread for the main loops; compute-pool threads carry no root, so systems are attributed by
# name prefix "server::" / known server plugins when on pool threads).
import json,sys,re,collections
path,t0,t1=sys.argv[1],float(sys.argv[2])*1e6,float(sys.argv[3])*1e6
N=int(sys.argv[4]) if len(sys.argv)>4 else 40
names={}
tot=collections.defaultdict(lambda: collections.defaultdict(float))
cnt=collections.defaultdict(collections.Counter)
stacks=collections.defaultdict(list)
roots=collections.defaultdict(float)   # (tid, root name) -> ms
tsre=re.compile(rb'"ts":([0-9.]+)\}')
for line in open(path,'rb'):
    if b'"ph":"M"' in line:
        d=json.loads(line.rstrip(b',\n')); names[d['tid']]=d['args']['name']; continue
    m=tsre.search(line)
    if not m: continue
    ts=float(m.group(1))
    if ts<t0-3e6: continue
    if ts>t1+3e6: break
    d=json.loads(line.rstrip(b',\n'))
    tid=d['tid']; name=d['name']; ph=d['ph']
    if ph=='B': stacks[tid].append((name,ts)); continue
    if ph!='E': continue
    st=stacks[tid]
    for i in range(len(st)-1,-1,-1):
        if st[i][0]==name: n,b=st.pop(i); rest=st[:i]; break
    else: continue
    b2,e2=max(b,t0),min(ts,t1)
    if e2<=b2: continue
    ms=(e2-b2)/1e3
    root=rest[0][0] if rest else name
    if not rest: roots[(tid,names.get(tid,str(tid)),name)]+=ms
    tot[tid][name]+=ms; cnt[tid][name]+=1
print("== root spans per thread (ms total in window):")
for k,v in sorted(roots.items(),key=lambda x:-x[1])[:25]:
    print(f"{v:10.1f}  tid {k[0]} [{k[1]}] {k[2][:80]}")
# merged over all threads
merged=collections.defaultdict(float); mc=collections.Counter()
for tid in tot:
    for n,v in tot[tid].items(): merged[n]+=v; mc[n]+=cnt[tid][n]
secs=(t1-t0)/1e6
print(f"\n== top spans merged over threads, ms per second of wall time (window {secs:.1f}s):")
for n,v in sorted(merged.items(),key=lambda x:-x[1])[:N]:
    print(f"{v/secs:9.1f} ms/s  {mc[n]/secs:7.1f}/s  {n.replace(chr(92)+chr(34),'')[:150]}")
