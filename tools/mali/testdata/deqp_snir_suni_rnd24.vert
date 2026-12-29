attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType2
{
	mediump vec2 m0;
	bvec3 m1;
	bvec4 m2;
	mediump vec2 m3[5];
	mediump samplerCube m4[4];
};
struct structType3
{
	bvec4 m0[4];
	mediump vec2 m1[1];
	mediump ivec2 m2;
	mediump mat3 m3[5];
	mediump vec4 m4;
};
struct structType1
{
	mediump vec2 m0;
	structType2 m1;
	mediump vec2 m2;
	structType3 m3;
	mediump mat2 m4[4];
};
struct structType0
{
	mediump vec3 m0;
	mediump mat4 m1;
	mediump ivec3 m2;
	structType1 m3;
};
uniform mediump ivec3 u_var0[3];
uniform structType0 u_var1;
uniform bvec3 u_var2[4];
uniform mediump mat3 u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	// UNUSED: u_var0[0]
	v_vtxOut *= compare_ivec3(u_var0[1], ivec3(-2, 6, 5));
	// UNUSED: u_var0[2]
	v_vtxOut *= compare_vec3(u_var1.m0, vec3(-8.18, 1.85, -4.82));
	v_vtxOut *= compare_mat4(u_var1.m1, mat4(-9.18, -4.43, -0.19, -8.17, 1.81, 1.56, 7.05, 5.48, 3.13, -5.58, -6.32, -7.42, -6.27, 5.44, 1.60, -3.37));
	v_vtxOut *= compare_ivec3(u_var1.m2, ivec3(0, 7, 10));
	v_vtxOut *= compare_vec2(u_var1.m3.m0, vec2(-0.98, -6.98));
	v_vtxOut *= compare_vec2(u_var1.m3.m1.m0, vec2(8.81, 6.86));
	v_vtxOut *= compare_bvec3(u_var1.m3.m1.m1, bvec3(true, true, false));
	v_vtxOut *= compare_bvec4(u_var1.m3.m1.m2, bvec4(false, true, true, false));
	// UNUSED: u_var1.m3.m1.m3[0]
	// UNUSED: u_var1.m3.m1.m3[1]
	v_vtxOut *= compare_vec2(u_var1.m3.m1.m3[2], vec2(-7.77, 8.34));
	// UNUSED: u_var1.m3.m1.m3[3]
	// UNUSED: u_var1.m3.m1.m3[4]
	// UNUSED: u_var1.m3.m1.m4[0]
	// UNUSED: u_var1.m3.m1.m4[1]
	v_vtxOut *= compare_vec4(textureCube(u_var1.m3.m1.m4[2], vec3(0.0)), vec4(0.34, 0.71, 0.60, 0.92));
	// UNUSED: u_var1.m3.m1.m4[3]
	v_vtxOut *= compare_vec2(u_var1.m3.m2, vec2(-4.84, -1.19));
	// UNUSED: u_var1.m3.m3.m0[0]
	// UNUSED: u_var1.m3.m3.m0[1]
	v_vtxOut *= compare_bvec4(u_var1.m3.m3.m0[2], bvec4(false, false, false, true));
	// UNUSED: u_var1.m3.m3.m0[3]
	v_vtxOut *= compare_vec2(u_var1.m3.m3.m1[0], vec2(-2.57, 6.30));
	v_vtxOut *= compare_ivec2(u_var1.m3.m3.m2, ivec2(-9, 3));
	// UNUSED: u_var1.m3.m3.m3[0]
	// UNUSED: u_var1.m3.m3.m3[1]
	v_vtxOut *= compare_mat3(u_var1.m3.m3.m3[2], mat3(0.87, -3.27, 9.21, 9.88, -7.58, 5.97, 5.43, 3.11, 0.01));
	// UNUSED: u_var1.m3.m3.m3[3]
	// UNUSED: u_var1.m3.m3.m3[4]
	v_vtxOut *= compare_vec4(u_var1.m3.m3.m4, vec4(0.51, 0.64, 8.73, -2.97));
	// UNUSED: u_var1.m3.m4[0]
	// UNUSED: u_var1.m3.m4[1]
	v_vtxOut *= compare_mat2(u_var1.m3.m4[2], mat2(9.21, -2.06, -0.38, 5.63));
	// UNUSED: u_var1.m3.m4[3]
	// UNUSED: u_var2[0]
	// UNUSED: u_var2[1]
	v_vtxOut *= compare_bvec3(u_var2[2], bvec3(false, false, true));
	// UNUSED: u_var2[3]
	v_vtxOut *= compare_mat3(u_var3, mat3(-8.57, 4.80, 2.60, -7.89, 1.94, -3.09, -6.75, 8.51, 2.34));
}
