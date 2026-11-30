attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump float u_var_0;
uniform mediump ivec3 u_var_1;
uniform mediump mat3 u_var_2;
uniform bvec2 u_var_3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_float(u_var_0, -3.43);
	v_vtxOut *= compare_ivec3(u_var_1, ivec3(-6, 6, -2));
	v_vtxOut *= compare_mat3(u_var_2, mat3(-4.96, -6.17, -1.18, -2.37, 3.17, 1.48, 7.82, -9.84, 0.46));
	v_vtxOut *= compare_bvec2(u_var_3, bvec2(true, true));
}
