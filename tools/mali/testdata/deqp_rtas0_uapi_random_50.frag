varying mediump float v_vtxOut;

struct structType0
{
	bvec4 m0;
	bool m1;
};
uniform structType0 u_var0;
uniform mediump mat4 u_var1;
uniform mediump ivec4 u_var2;
uniform mediump vec4 u_var3[5];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_bvec4(u_var0.m0, bvec4(false, false, false, false));
	result *= compare_bool(u_var0.m1, false);
	result *= compare_mat4(u_var1, mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	result *= compare_ivec4(u_var2, ivec4(0, 0, 0, 0));
	// UNUSED: u_var3[0]
	// UNUSED: u_var3[1]
	result *= compare_vec4(u_var3[2], vec4(0.00, 0.00, 0.00, 0.00));
	// UNUSED: u_var3[3]
	// UNUSED: u_var3[4]
    gl_FragColor = vec4(result, result, result, 1.0);
}
