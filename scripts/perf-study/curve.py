import json,sys
every=int(sys.argv[2]) if len(sys.argv)>2 else 5
for l in open(sys.argv[1]):
  d=json.loads(l)
  if 't' in d and (int(d['t'])%every==0):
    f=lambda k: d[k] and round(d[k]['mean'],1)
    print(round(d['t']), d['phase'][:10], d['state'][:8], 'frame',f('frame_ms'),'p95',d['frame_ms'] and round(d['frame_ms']['p95'],1),'main',f('main_ms'),'gpu',f('gpu_frame_ms'),'rt',f('render_total_ms'), 'chunks',d['scene'] and d['scene']['chunks'], 'ents',d['scene'] and d['scene']['entities_solid_liquid'],'tris',d['scene'] and round(sum(d['scene']['triangles'])/1e6,1), 'shown',d['meshes_shown'], 'rss',round(d['rss_mib']))
  elif "t" not in d and "summary" not in d and "archetypes_at" not in d: print(l[:200])
