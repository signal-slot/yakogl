attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType9
{
	bvec2 m0;
	mediump mat2 m1;
	mediump vec3 m2[1];
	mediump mat2 m3[5];
};
struct structType8
{
	mediump vec4 m0[1];
	structType9 m1;
	bvec3 m2;
	mediump vec2 m3;
};
struct structType7
{
	mediump float m0[4];
	structType8 m1;
	bool m2;
	mediump mat2 m3[5];
	bvec4 m4;
};
uniform bvec4 u_var0[3];
uniform structType7 u_var1;
uniform mediump float u_var2;
uniform bool u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec4(u_var0[0], bvec4(true, true, false, false));
	v_vtxOut *= compare_bvec4(u_var0[1], bvec4(false, true, false, false));
	v_vtxOut *= compare_bvec4(u_var0[2], bvec4(false, false, false, true));
	v_vtxOut *= compare_float(u_var1.m0[0], -7.65);
	v_vtxOut *= compare_float(u_var1.m0[1], 9.51);
	v_vtxOut *= compare_float(u_var1.m0[2], 1.33);
	v_vtxOut *= compare_float(u_var1.m0[3], -5.36);
	v_vtxOut *= compare_vec4(u_var1.m1.m0[0], vec4(-8.64, -2.99, 4.24, 0.04));
	v_vtxOut *= compare_bvec2(u_var1.m1.m1.m0, bvec2(true, true));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m1, mat2(4.00, -5.85, -0.63, -6.49));
	v_vtxOut *= compare_vec3(u_var1.m1.m1.m2[0], vec3(8.06, -7.91, -5.52));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m3[0], mat2(-5.05, -1.29, 0.42, -9.55));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m3[1], mat2(-1.66, 8.38, 9.18, 2.03));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m3[2], mat2(-5.39, 1.92, 2.92, 4.43));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m3[3], mat2(0.32, -7.22, 4.10, 1.49));
	v_vtxOut *= compare_mat2(u_var1.m1.m1.m3[4], mat2(-0.12, 1.51, -3.52, 1.66));
	v_vtxOut *= compare_bvec3(u_var1.m1.m2, bvec3(true, true, true));
	v_vtxOut *= compare_vec2(u_var1.m1.m3, vec2(-4.86, -2.03));
	v_vtxOut *= compare_bool(u_var1.m2, false);
	v_vtxOut *= compare_mat2(u_var1.m3[0], mat2(-2.53, 0.69, 1.47, -1.76));
	v_vtxOut *= compare_mat2(u_var1.m3[1], mat2(5.30, 4.80, 7.47, -5.77));
	v_vtxOut *= compare_mat2(u_var1.m3[2], mat2(-2.73, 9.90, -8.82, -3.26));
	v_vtxOut *= compare_mat2(u_var1.m3[3], mat2(8.66, -0.77, -0.74, 6.06));
	v_vtxOut *= compare_mat2(u_var1.m3[4], mat2(0.44, -9.06, 6.00, 1.23));
	v_vtxOut *= compare_bvec4(u_var1.m4, bvec4(false, true, true, true));
	v_vtxOut *= compare_float(u_var2, 4.65);
	v_vtxOut *= compare_bool(u_var3, true);
}
