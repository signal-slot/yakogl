attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump samplerCube m0[4];
};
uniform bvec4 u_var0;
uniform bvec2 u_var1;
uniform bool u_var2[5];
uniform structType0 u_var3;
uniform mediump int u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec4(u_var0, bvec4(true, false, true, true));
	v_vtxOut *= compare_bvec2(u_var1, bvec2(true, true));
	// UNUSED: u_var2[0]
	// UNUSED: u_var2[1]
	v_vtxOut *= compare_bool(u_var2[2], true);
	// UNUSED: u_var2[3]
	// UNUSED: u_var2[4]
	// UNUSED: u_var3.m0[0]
	// UNUSED: u_var3.m0[1]
	v_vtxOut *= compare_vec4(textureCube(u_var3.m0[2], vec3(0.0)), vec4(0.39, 0.05, 0.97, 0.11));
	// UNUSED: u_var3.m0[3]
	v_vtxOut *= compare_int(u_var4, -3);
}
