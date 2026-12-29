attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump vec3 m0;
};
uniform structType0 u_var0;
uniform mediump vec2 u_var1;
uniform mediump mat4 u_var2;
uniform mediump mat4 u_var3[3];
uniform mediump vec4 u_var4[5];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec3(u_var0.m0, vec3(-3.17, -8.83, 4.05));
	// UNUSED: u_var1
	v_vtxOut *= compare_mat4(u_var2, mat4(-4.54, 3.41, -1.64, -2.00, 8.32, 3.05, -5.82, -7.11, 7.42, 2.02, -7.80, -2.89, -8.12, -5.76, 9.05, 3.28));
	// UNUSED: u_var3[0]
	v_vtxOut *= compare_mat4(u_var3[1], mat4(-1.60, 4.53, 5.74, -7.56, -3.98, 3.81, -5.00, 4.00, -8.84, 5.05, -2.70, -4.85, -5.66, -5.86, -3.88, 1.07));
	// UNUSED: u_var3[2]
	v_vtxOut *= compare_vec4(u_var4[0], vec4(-3.04, 4.41, -8.45, 1.85));
	// UNUSED: u_var4[1]
	v_vtxOut *= compare_vec4(u_var4[2], vec4(-5.93, -7.96, -3.09, 2.52));
	// UNUSED: u_var4[3]
	v_vtxOut *= compare_vec4(u_var4[4], vec4(-7.03, -8.62, 0.04, -7.58));
}
