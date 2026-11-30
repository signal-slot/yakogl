attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform bvec2 u_var0[2];
uniform mediump int u_var1;
uniform mediump float u_var2[5];
uniform mediump ivec2 u_var3;
uniform mediump mat2 u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	// UNUSED: u_var0[0]
	v_vtxOut *= compare_bvec2(u_var0[1], bvec2(false, false));
	v_vtxOut *= compare_int(u_var1, 0);
	// UNUSED: u_var2[0]
	// UNUSED: u_var2[1]
	v_vtxOut *= compare_float(u_var2[2], 0.00);
	// UNUSED: u_var2[3]
	// UNUSED: u_var2[4]
	v_vtxOut *= compare_ivec2(u_var3, ivec2(0, 0));
	v_vtxOut *= compare_mat2(u_var4, mat2(0.00, 0.00, 0.00, 0.00));
}
