varying mediump float v_vtxOut;

struct structType0
{
	bvec4 m0[3];
	mediump int m1[1];
};
uniform mediump sampler2D u_var0;
uniform bvec4 u_var1;
uniform structType0 u_var2;
uniform mediump ivec3 u_var3;
uniform bvec4 u_var4[5];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_vec4(texture2D(u_var0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var1
	result *= compare_bvec4(u_var2.m0[0], bvec4(false, false, false, false));
	// UNUSED: u_var2.m0[1]
	result *= compare_bvec4(u_var2.m0[2], bvec4(false, false, false, false));
	// UNUSED: u_var2.m1[0]
	result *= compare_ivec3(u_var3, ivec3(0, 0, 0));
	// UNUSED: u_var4[0]
	result *= compare_bvec4(u_var4[1], bvec4(false, false, false, false));
	// UNUSED: u_var4[2]
	result *= compare_bvec4(u_var4[3], bvec4(false, false, false, false));
	// UNUSED: u_var4[4]
    gl_FragColor = vec4(result, result, result, 1.0);
}
