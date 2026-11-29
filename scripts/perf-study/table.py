import json,sys,os,statistics as st
rows=[]
print("| run | frame mean | p50 | p95 | p99 | FPS | main mean | main p95 | render thr | GPU frame | GPU spans: opaque / prepass / rest | prims out (opaque) | VS inv (opaque) | FS inv (opaque) | chunks | tris total / in frustum | RSS MiB | VRAM max MiB | GPU util |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
for run in sys.argv[1:]:
    p=os.path.join(run,'probe.jsonl'); name=os.path.basename(run.rstrip('/'))
    if not os.path.exists(p): continue
    L=[json.loads(l) for l in open(p)]
    S=[l for l in L if l.get('summary')]
    if not S: print(f"| {name} | no summary |"); continue
    s=S[0]; f=s['frame_ms']; m=s['main_ms']; g=s.get('gpu_frame_ms') or {'mean':float('nan')}
    P=s['passes']; gp=lambda k: P.get(f'render/{k}/elapsed_gpu',0)
    rest=sum(v for k,v in P.items() if k.endswith('elapsed_gpu'))-gp('main_opaque_pass_3d')-gp('early prepass')
    sc=s['scene']
    gpu=os.path.join(run,'gpu.csv'); util=vram=0
    if os.path.exists(gpu):
        rowsg=[x.split(',') for x in open(gpu) if x.count(',')>=3]
        u=[int(r[1].split()[0]) for r in rowsg]; vram=max(int(r[2].split()[0]) for r in rowsg)
        n=int(f['n']*f['mean']/1000); tail=u[-n-5:-5] if len(u)>n+5 else u
        util=st.mean(tail) if tail else 0
    print(f"| {name} | {f['mean']:.2f} | {f['p50']:.2f} | {f['p95']:.2f} | {f['p99']:.2f} | {1000/f['mean']:.0f} | {m['mean']:.2f} | {m['p95']:.2f} | {s['render_total_ms']['mean']:.2f} | {g['mean']:.2f} | {gp('main_opaque_pass_3d'):.2f} / {gp('early prepass'):.2f} / {rest:.2f} | {P.get('render/main_opaque_pass_3d/clipper_primitives_out',0)/1e6:.1f}M | {P.get('render/main_opaque_pass_3d/vertex_shader_invocations',0)/1e6:.1f}M | {P.get('render/main_opaque_pass_3d/fragment_shader_invocations',0)/1e6:.2f}M | {sc['chunks']} | {sum(sc['triangles'])/1e6:.1f}M / {sum(sc['triangles_in_frustum'])/1e6:.1f}M | {s['rss_mib']:.0f} | {vram} | {util:.0f}% |")
