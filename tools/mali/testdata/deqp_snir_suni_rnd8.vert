attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump vec2 m0;
};
struct structType3
{
	mediump ivec4 m0;
	mediump vec3 m1[1];
	mediump vec3 m2[3];
	mediump ivec2 m3[1];
};
struct structType2
{
	structType3 m0;
	mediump mat2 m1[2];
};
struct structType1
{
	bvec4 m0;
	structType2 m1;
	bvec3 m2[5];
	mediump mat3 m3;
	mediump float m4;
};
uniform mediump ivec3 u_var0;
uniform structType0 u_var1;
uniform mediump vec4 u_var2;
uniform structType1 u_var3;
uniform mediump mat2 u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_ivec3(u_var0, ivec3(-2, -1, 1));
	v_vtxOut *= compare_vec2(u_var1.m0, vec2(9.94, 8.63));
	v_vtxOut *= compare_vec4(u_var2, vec4(-1.88, -7.88, -8.94, 2.11));
	v_vtxOut *= compare_bvec4(u_var3.m0, bvec4(false, false, false, false));
	v_vtxOut *= compare_ivec4(u_var3.m1.m0.m0, ivec4(-5, 3, 1, 6));
	v_vtxOut *= compare_vec3(u_var3.m1.m0.m1[0], vec3(-2.05, -9.11, -3.39));
	// UNUSED: u_var3.m1.m0.m2[0]
	v_vtxOut *= compare_vec3(u_var3.m1.m0.m2[1], vec3(3.44, -7.53, 2.17));
	// UNUSED: u_var3.m1.m0.m2[2]
	v_vtxOut *= compare_ivec2(u_var3.m1.m0.m3[0], ivec2(-1, -7));
	// UNUSED: u_var3.m1.m1[0]
	v_vtxOut *= compare_mat2(u_var3.m1.m1[1], mat2(-3.00, 0.16, -4.94, 7.83));
	// UNUSED: u_var3.m2[0]
	// UNUSED: u_var3.m2[1]
	v_vtxOut *= compare_bvec3(u_var3.m2[2], bvec3(false, false, false));
	// UNUSED: u_var3.m2[3]
	// UNUSED: u_var3.m2[4]
	v_vtxOut *= compare_mat3(u_var3.m3, mat3(2.33, -7.49, 4.47, -4.38, 7.90, 4.38, -6.68, -4.32, -1.87));
	v_vtxOut *= compare_float(u_var3.m4, -2.43);
	v_vtxOut *= compare_mat2(u_var4, mat2(-1.84, 3.01, -4.74, -6.64));
}
