# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
import re,sys
t=open(sys.argv[1]).read().split('\n')
dumps=[];cur=None;names=[]
for l in t:
    if l.startswith('shader: MESA_SHADER_FRAGMENT'):
        cur={'passes':names,'lines':[]};dumps.append(cur);names=[]
    elif re.match(r'^[a-z_0-9]+$',l): names.append(l); cur=None
    elif cur is not None: cur['lines'].append(l)
sel=None
for i,d in enumerate(dumps):
    if 'nir_opt_vectorize' in d['passes']: sel=i-1;break
d=dumps[sel]; defs={}
for l in d['lines']:
    m=re.match(r'\s*(\d+)(?:x\d+)?\s+(?:div |con )?%(\d+) = (\S+) (.*)',l)
    if m: defs[m.group(2)]=(m.group(3),m.group(4))
def lab(v):
    op,args=defs[v]
    if op=='fadd':
        k=re.search(r'\((-?[\d.]+)\)',args); x=-float(k.group(1)); return int(x+0.02)-1
    srcs=re.findall(r'%(\d+)',re.sub(r'\(.*?\)','',args))
    if op=='fabs': return lab(srcs[0])
    if op=='fmax':
        a,b=lab(srcs[0]),lab(srcs[1])
        if a==b and isinstance(a,int): return a
        return (a,b)
    return op+'?'
def s(x): return 'e%d'%x if isinstance(x,int) else ('max(%s,%s)'%(s(x[0]),s(x[1])) if isinstance(x,tuple) else x)
for k,(op,args) in defs.items():
    if op=='flt': print(s(lab(re.findall(r'%(\d+)',args)[0])))
