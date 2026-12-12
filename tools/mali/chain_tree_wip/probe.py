# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# usage: probe.py KINDS outdir   (KINDS like fvffv; f float, v vec4, 2 mat2(not yet))
import sys,os,subprocess,re
kinds=sys.argv[1]; out=sys.argv[2]; os.makedirs(out,exist_ok=True)
mem={'f':'float','v':'vec4','a':'mat2','b':'mat4','2':'vec2'}
decl='\n'.join('\tmediump %s m%d;'%(mem[k],i) for i,k in enumerate(kinds))
body=[]
for i,k in enumerate(kinds):
    if k=='f': body.append('\tresult *= compare_float(u_var.m%d, %d.0);'%(i,i+1))
    elif k=='v': body.append('\tresult *= compare_vec4(u_var.m%d, vec4(%d.125, %d.25, %d.375, %d.5));'%(i,i+1,i+1,i+1,i+1))
    elif k=='2': body.append('\tresult *= compare_vec2(u_var.m%d, vec2(%d.125, %d.25));'%(i,i+1,i+1))
    elif k=='a': body.append('\tresult *= compare_mat2(u_var.m%d, mat2(%s));'%(i,', '.join('%d.%s'%(i+1,f) for f in ['125','25','375','5'])))
    elif k=='b': body.append('\tresult *= compare_mat4(u_var.m%d, mat4(%s));'%(i,', '.join('%d.%03d'%(i+1,(j+1)*31) for j in range(16))))
fs='''varying mediump float v_vtxOut;

struct structType
{
%s
};
uniform structType u_var;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }

void main (void)
{
    mediump float result = v_vtxOut;
%s
    gl_FragColor = vec4(result, result, result, 1.0);
}
'''%(decl,'\n'.join(body))
open(out+'/p.frag','w').write(fs)
open(out+'/p.vert','w').write(open(sys.argv[3]).read())
