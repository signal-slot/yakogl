attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump mat4 u_var0[5];
uniform mediump ivec2 u_var1;
uniform bool u_var2;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_mat4(u_var0[0], mat4(-3.17, -4.38, 9.60, 5.97, 1.56, 3.86, 1.54, -7.57, 3.51, -7.07, 1.85, 7.26, 9.88, -1.15, 1.50, -6.52));
	// UNUSED: u_var0[1]
	v_vtxOut *= compare_mat4(u_var0[2], mat4(1.96, 9.36, 7.78, -1.49, 1.14, -2.73, -8.05, 9.55, 7.17, -9.62, 6.26, -6.70, -8.71, 1.02, -0.61, 3.47));
	// UNUSED: u_var0[3]
	v_vtxOut *= compare_mat4(u_var0[4], mat4(-8.31, 3.36, 0.41, -2.31, 5.91, -4.39, -5.57, 5.29, -6.40, -7.18, -9.00, 2.32, 4.83, 8.29, 8.93, 5.74));
	// UNUSED: u_var1
	v_vtxOut *= compare_bool(u_var2, true);
}
