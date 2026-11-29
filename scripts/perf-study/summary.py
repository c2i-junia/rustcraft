import json,sys,os,statistics as st
for run in sys.argv[1:]:
    p=os.path.join(run,'probe.jsonl') if os.path.isdir(run) else run
    lines=[json.loads(l) for l in open(p)]
    S=[l for l in lines if l.get('summary')]
    settle=[l for l in lines if 'settled_at' in l]
    name=os.path.basename(os.path.dirname(p))
    if not S: print(name,'NO SUMMARY'); continue
    s=S[0]; f=s['frame_ms']; m=s['main_ms']; r=s['render_total_ms']; rp=s['render_prepare_ms']; rg=s['render_graph_ms']
    gpu={k[7:-12]:v for k,v in s['passes'].items() if k.endswith('/elapsed_gpu')}
    cpu={k[7:-12]:v for k,v in s['passes'].items() if k.endswith('/elapsed_cpu')}
    prims={k[7:-23]:v for k,v in s['passes'].items() if k.endswith('clipper_primitives_out')}
    vsi={k[7:-27]:v for k,v in s['passes'].items() if k.endswith('vertex_shader_invocations')}
    fsi={k[7:-29]:v for k,v in s['passes'].items() if k.endswith('fragment_shader_invocations')}
    sc=s['scene']
    # loading frames
    load=[l for l in lines if l.get('phase')=='Loading' and l.get('state')=='Game' and l['frame_ms']]
    lf=[l['frame_ms']['mean'] for l in load]
    print(f"== {name}: frame mean {f['mean']:.2f} p50 {f['p50']:.2f} p95 {f['p95']:.2f} p99 {f['p99']:.2f} max {f['max']:.1f} (n={f['n']}, fps {1000/f['mean']:.1f})")
    print(f"   main mean {m['mean']:.2f} p95 {m['p95']:.2f} | render thread total {r['mean']:.2f} (prepare+acquire {rp['mean']:.2f}, graph {rg['mean']:.2f}) | gpu passes sum {sum(gpu.values()):.2f} ms | GPU frame (timestamps) {('mean %.2f p95 %.2f' % (s['gpu_frame_ms']['mean'], s['gpu_frame_ms']['p95'])) if s.get('gpu_frame_ms') else 'n/a'}")
    print("   gpu top:", ", ".join(f"{k} {v:.2f}" for k,v in sorted(gpu.items(),key=lambda x:-x[1])[:8]))
    print("   prims out:", ", ".join(f"{k} {v/1e6:.2f}M" for k,v in sorted(prims.items(),key=lambda x:-x[1])[:6] if v>1000))
    print("   vs inv:", ", ".join(f"{k} {v/1e6:.2f}M" for k,v in sorted(vsi.items(),key=lambda x:-x[1])[:6] if v>1000), "| fs inv:", ", ".join(f"{k} {v/1e6:.2f}M" for k,v in sorted(fsi.items(),key=lambda x:-x[1])[:5] if v>1000))
    if sc: print(f"   scene chunks {sc['chunks']} groups {sc['groups']} yr {sc['chunk_y_range']} ents {sc['entities_solid_liquid']} inFrustum {sc['entities_in_frustum']} tris {[round(x/1e6,2) for x in sc['triangles']]}M inFrustum {[round(x/1e6,2) for x in sc['triangles_in_frustum']]}M verts {[round(x/1e6,2) for x in sc['vertices']]}M casters {sc['shadow_casting_chunk_entities']} ({sc['shadow_caster_triangles']/1e6:.2f}M tris) mesh3d {sc['mesh3d_entities']} all_ents {sc['all_entities']} cascades {sc['cascades']}")
    print(f"   rss {s['rss_mib']:.0f} MiB, meshes started/shown during measure {s['meshes_started_during']}/{s['meshes_shown_during']}, settled {settle[0]['settled_at']-settle[0]['in_game_at']:.1f}s after in-game (in game at {settle[0]['in_game_at']:.1f}s) ; loading frame mean per-second: min {min(lf) if lf else 0:.1f} max {max(lf) if lf else 0:.1f} median {st.median(lf) if lf else 0:.1f}")
    g=os.path.join(os.path.dirname(p),'gpu.csv')
    if os.path.exists(g):
        u=[int(x.split(',')[1].strip().split()[0]) for x in open(g) if x.count(',')>=3]
        tail=u[-int(f['n']*f['mean']/1000)-6:-6] if len(u)>30 else u
        print(f"   nvidia-smi util during measure ~ {st.mean(tail) if tail else 0:.0f}% ; vram used max {max(int(x.split(',')[2].strip().split()[0]) for x in open(g) if x.count(',')>=3)} MiB")
