# trace_split.py TRACE T0 T1 SERVER_TID [N]: top spans of the server thread, and of the client (all other threads), in ms per client frame
import json,sys,re,collections
path,t0,t1=sys.argv[1],float(sys.argv[2])*1e6,float(sys.argv[3])*1e6
stids=set()
N=int(sys.argv[5]) if len(sys.argv)>5 else 40
srv=collections.defaultdict(float); cli=collections.defaultdict(float); main0=collections.defaultdict(float)
sc=collections.Counter(); cc=collections.Counter()
stacks=collections.defaultdict(list)
tsre=re.compile(rb'"ts":([0-9.]+)\}')
for line in open(path,'rb'):
    m=tsre.search(line)
    if not m: continue
    ts=float(m.group(1))
    if ts<t0-3e6: continue
    if ts>t1+3e6: break
    d=json.loads(line.rstrip(b',\n'))
    tid=d['tid']; name=d['name'].replace('\\"','').replace('"',''); ph=d['ph']
    if 'name=server::' in name: stids.add(tid)
    if ph=='B': stacks[tid].append((name,ts)); continue
    if ph!='E': continue
    st=stacks[tid]
    for i in range(len(st)-1,-1,-1):
        if st[i][0]==name: n,b=st.pop(i); depth=i; break
    else: continue
    b2,e2=max(b,t0),min(ts,t1)
    if e2<=b2: continue
    ms=(e2-b2)/1e3
    if ts<t0: continue
    if tid in stids: srv[name]+=ms; sc[name]+=1
    else:
        cli[name]+=ms; cc[name]+=1
        if tid==0 and depth<=4: main0[name]+=ms
frames=cc.get('sub app: name=RenderApp',1)
secs=(t1-t0)/1e6
print(f"client frames in window: {frames} ({frames/secs:.1f} fps); server loop turns: {sc.get('main app:',0)}; ticks {sc.get('schedule: name=FixedUpdate',0)}")
print("\n== CLIENT (all threads but the server's), ms per client frame (summed over threads), calls per frame")
for n,v in sorted(cli.items(),key=lambda x:-x[1])[:N]: print(f"{v/frames:8.2f}  {cc[n]/frames:6.1f}  {n[:140]}")
print("\n== CLIENT main thread (tid 0) shallow spans, ms per frame")
for n,v in sorted(main0.items(),key=lambda x:-x[1])[:25]: print(f"{v/frames:8.2f}  {n[:140]}")
ticks=max(sc.get('schedule: name=FixedUpdate',1),1)
print(f"\n== SERVER thread, ms per tick ({ticks} ticks; % of wall = sum/secs)")
for n,v in sorted(srv.items(),key=lambda x:-x[1])[:N//2]: print(f"{v/ticks:8.2f} ms/tick {100*v/1e3/secs:5.1f}%  {sc[n]/ticks:5.1f}/tick  {n[:130]}")
