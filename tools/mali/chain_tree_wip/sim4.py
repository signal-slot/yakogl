# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
import sys
def sim(kinds, rf=1, rv=3, ftail=True, vtail=True, maxpass=16, trace=False, usefc=True):
    n=len(kinds)
    ready=[{'f':rf,'2':1,'a':1,'v':rv,'b':5}[k] for k in kinds]
    tailp=[ftail if k=='f' else vtail for k in kinds]
    ins={}; nid=[0]
    def new(op,src,pos,cond=None,elem=None,d=0):
        i=nid[0]; nid[0]+=1
        ins[i]=dict(op=op,src=src,pos=pos,cond=cond,elem=elem,removed=False,d=d); return i
    prev='L'
    for i in range(n): prev=new('fmul',prev,(float(i),),elem=i)
    root=[prev]
    def users(x): return [j for j,v in ins.items() if not v['removed'] and v['src']==x]
    def replace(x,nw):
        us=users(x)
        for u in us: ins[u]['src']=nw
        if root[0]==x: root[0]=nw
        ins[x]['removed']=True
        return us
    for p in range(1,maxpass):
        for v in ins.values(): v['d']=0
        while True:
            dead=[j for j,v in ins.items() if not v['removed'] and j!=root[0] and not users(j)]
            if not dead: break
            for j in dead: ins[j]['removed']=True
        order=sorted([j for j,v in ins.items() if not v['removed']],key=lambda j:(ins[j]['pos'],j))
        wl=[('init',j) for j in reversed(order)]; done=set()
        # vector/float factors becoming b2f in this pass: their fmul pushed to tail after the initial list position
        while wl:
            src,x=wl.pop(0)
            if x in done or ins[x]['removed']: continue
            v=ins[x]; nw=None
            pos=v['pos']
            if v['op']=='fmul':
                e=v['elem']
                if ready[e]<p or (ready[e]==p and (src=='tail' or not tailp[e])):
                    s=new('fc',v['src'],pos+(-2,)) if usefc else None
                    nw=new('bcsel',s if usefc else v['src'],pos+(-1,),cond=('e',e),d=nid[0]+1000)
                elif ready[e]==p and src=='init':
                    # the factor's rewrite (after M in reverse order) pushes M: right after M's own turn
                    wl.append(('tail',x)); continue
            elif v['op']=='fc':
                if src=='init': nw=v['src']
            elif v['op']=='bcsel' and v['src']!='L' and ins[v['src']]['op']=='bcsel' and len(users(v['src']))==1 and v['d']==ins[v['src']]['d']:
                y=ins[v['src']]
                nw=new('bcsel',y['src'],pos+(-1,),cond=('and',v['cond'],y['cond']),d=v['d'])
            if nw is None: continue
            done.add(x)
            us=replace(x,nw)
            for u in us:
                if ins[u]['op']!='fc': wl.append(('tail',u))
    r=ins[root[0]]
    def s(c): return 'e%d'%c[1] if c[0]=='e' else 'max(%s,%s)'%(s(c[1]),s(c[2]))
    if r['op']!='bcsel' or r['src']!='L': return 'UNFINISHED'
    return s(r['cond'])
if __name__=='__main__':
    data=[l.split() for l in open(sys.argv[1]) if len(l.split())==2]
    for uf in (True,False):
     for rv in (2,3,4):
      for ft in (True,False):
       for vt in (True,False):
        bad=[(k,t,sim(k,1,rv,ft,vt,usefc=uf)) for k,t in data if sim(k,1,rv,ft,vt,usefc=uf)!=t]
        print(uf,rv,ft,vt,len(data)-len(bad),'/',len(data), bad[:3])
