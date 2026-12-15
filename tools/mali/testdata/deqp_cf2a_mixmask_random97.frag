varying mediump float v_vtxOut;

uniform bvec4 u_var0;
uniform mediump vec4 u_var1[2];
uniform mediump ivec2 u_var2;
uniform bool u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_bvec4(u_var0, bvec4(true, false, true, true));
	// UNUSED: u_var1[0]
	result *= compare_vec4(u_var1[1], vec4(3.22, 3.73, 5.86, -4.94));
	// UNUSED: u_var2
	result *= compare_bool(u_var3, true);
    gl_FragColor = vec4(result, result, result, 1.0);
}
