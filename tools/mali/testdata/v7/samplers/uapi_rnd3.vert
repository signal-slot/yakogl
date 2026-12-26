/* dEQP-GLES2.functional.uniform_api.random.3, as dEQP's log printed it */
attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	bvec3 m0;
	mediump samplerCube m1[1];
};
struct structType3
{
	mediump int m0;
};
struct structType2
{
	bvec3 m0;
	structType3 m1;
};
struct structType5
{
	bvec4 m0;
	mediump ivec2 m1;
	mediump vec4 m2[4];
};
struct structType4
{
	mediump vec4 m0;
	structType5 m1[3];
	mediump sampler2D m2[1];
};
struct structType1
{
	mediump sampler2D m0;
	structType2 m1[2];
	structType4 m2[5];
};
struct structType8
{
	bool m0;
	mediump mat3 m1[2];
};
struct structType7
{
	mediump ivec2 m0[5];
	mediump samplerCube m1[3];
	structType8 m2;
	bvec2 m3[3];
};
struct structType6
{
	structType7 m0[2];
	bvec3 m1;
	mediump mat2 m2[4];
};
uniform bvec2 u_var0;
uniform structType0 u_var1;
uniform bvec2 u_var2[3];
uniform structType1 u_var3;
uniform structType6 u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec2(u_var0, bvec2(true, true));
	v_vtxOut *= compare_bvec3(u_var1.m0, bvec3(true, true, false));
	v_vtxOut *= compare_vec4(textureCube(u_var1.m1[0], vec3(0.0)), vec4(0.97, 0.27, 0.21, 0.27));
	v_vtxOut *= compare_bvec2(u_var2[0], bvec2(false, true));
	v_vtxOut *= compare_bvec2(u_var2[1], bvec2(true, true));
	v_vtxOut *= compare_bvec2(u_var2[2], bvec2(false, true));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m0, vec2(0.0)), vec4(0.19, 0.80, 0.41, 0.72));
	v_vtxOut *= compare_bvec3(u_var3.m1[0].m0, bvec3(true, true, false));
	v_vtxOut *= compare_int(u_var3.m1[0].m1.m0, -2);
	v_vtxOut *= compare_bvec3(u_var3.m1[1].m0, bvec3(false, false, true));
	v_vtxOut *= compare_int(u_var3.m1[1].m1.m0, 3);
	v_vtxOut *= compare_vec4(u_var3.m2[0].m0, vec4(-0.17, -2.54, -3.25, 6.23));
	v_vtxOut *= compare_bvec4(u_var3.m2[0].m1[0].m0, bvec4(false, true, true, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[0].m1[0].m1, ivec2(1, 9));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[0].m2[0], vec4(9.82, 1.59, -6.52, 3.19));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[0].m2[1], vec4(8.21, -2.43, -6.40, -0.62));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[0].m2[2], vec4(-2.63, 6.16, -0.17, 4.35));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[0].m2[3], vec4(6.54, -7.20, -0.65, 9.82));
	v_vtxOut *= compare_bvec4(u_var3.m2[0].m1[1].m0, bvec4(true, false, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[0].m1[1].m1, ivec2(10, 9));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[1].m2[0], vec4(-5.54, 9.61, 1.78, 4.18));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[1].m2[1], vec4(-0.28, -9.79, 7.31, 1.43));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[1].m2[2], vec4(-5.22, 8.57, -7.42, 0.43));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[1].m2[3], vec4(2.47, -7.02, -5.74, -1.87));
	v_vtxOut *= compare_bvec4(u_var3.m2[0].m1[2].m0, bvec4(true, true, false, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[0].m1[2].m1, ivec2(7, 5));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[2].m2[0], vec4(7.62, -6.41, 1.38, 5.25));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[2].m2[1], vec4(4.69, -9.64, 6.50, -7.20));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[2].m2[2], vec4(1.14, 2.83, 0.30, 7.90));
	v_vtxOut *= compare_vec4(u_var3.m2[0].m1[2].m2[3], vec4(2.33, -8.43, -7.80, 7.75));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[0].m2[0], vec2(0.0)), vec4(0.03, 0.10, 0.23, 0.47));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m0, vec4(5.98, 8.79, -4.53, 7.01));
	v_vtxOut *= compare_bvec4(u_var3.m2[1].m1[0].m0, bvec4(false, false, false, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[1].m1[0].m1, ivec2(1, -8));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[0].m2[0], vec4(-7.71, 1.42, -4.36, -3.74));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[0].m2[1], vec4(9.84, -7.14, -6.23, 6.47));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[0].m2[2], vec4(4.25, -6.97, -6.82, -1.80));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[0].m2[3], vec4(-4.25, 7.51, 9.67, -9.23));
	v_vtxOut *= compare_bvec4(u_var3.m2[1].m1[1].m0, bvec4(true, true, true, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[1].m1[1].m1, ivec2(6, 3));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[1].m2[0], vec4(4.46, -7.11, 2.04, 8.97));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[1].m2[1], vec4(5.60, 0.48, 7.00, -8.67));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[1].m2[2], vec4(-6.03, -8.98, -9.56, 9.16));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[1].m2[3], vec4(-7.00, 3.87, 1.86, -6.66));
	v_vtxOut *= compare_bvec4(u_var3.m2[1].m1[2].m0, bvec4(false, false, false, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[1].m1[2].m1, ivec2(0, -10));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[2].m2[0], vec4(5.96, 0.36, 2.30, -3.09));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[2].m2[1], vec4(9.08, 0.49, 2.64, 9.57));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[2].m2[2], vec4(-8.85, -0.33, -1.09, -2.17));
	v_vtxOut *= compare_vec4(u_var3.m2[1].m1[2].m2[3], vec4(-7.32, 0.84, 1.08, -5.54));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[1].m2[0], vec2(0.0)), vec4(0.53, 0.08, 0.96, 0.41));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m0, vec4(4.38, -1.69, -7.43, -6.72));
	v_vtxOut *= compare_bvec4(u_var3.m2[2].m1[0].m0, bvec4(true, false, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[2].m1[0].m1, ivec2(-4, 1));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[0].m2[0], vec4(-4.27, 4.86, 9.08, -2.78));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[0].m2[1], vec4(6.14, 6.46, 2.90, 0.85));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[0].m2[2], vec4(0.07, -9.17, -5.96, -1.71));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[0].m2[3], vec4(-6.59, 0.97, 6.73, -4.67));
	v_vtxOut *= compare_bvec4(u_var3.m2[2].m1[1].m0, bvec4(true, true, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[2].m1[1].m1, ivec2(-8, 2));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[1].m2[0], vec4(-8.73, -4.35, 3.96, 5.73));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[1].m2[1], vec4(-4.60, 8.70, 9.73, 7.54));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[1].m2[2], vec4(0.80, 3.43, -5.55, 0.52));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[1].m2[3], vec4(6.75, 2.15, -8.15, -6.60));
	v_vtxOut *= compare_bvec4(u_var3.m2[2].m1[2].m0, bvec4(false, false, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[2].m1[2].m1, ivec2(1, -7));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[2].m2[0], vec4(-9.62, 2.42, -8.18, -0.10));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[2].m2[1], vec4(-8.42, 9.78, 1.67, -8.64));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[2].m2[2], vec4(0.98, 1.85, 6.36, -7.37));
	v_vtxOut *= compare_vec4(u_var3.m2[2].m1[2].m2[3], vec4(-9.16, -8.61, 8.78, 4.75));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[2].m2[0], vec2(0.0)), vec4(0.09, 0.39, 0.18, 0.50));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m0, vec4(-5.48, -3.07, -6.52, 1.50));
	v_vtxOut *= compare_bvec4(u_var3.m2[3].m1[0].m0, bvec4(false, true, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[3].m1[0].m1, ivec2(5, -10));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[0].m2[0], vec4(0.01, -6.71, 1.33, 8.43));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[0].m2[1], vec4(7.74, 9.59, -4.14, -7.62));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[0].m2[2], vec4(-8.14, 9.38, -6.10, -8.65));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[0].m2[3], vec4(-2.35, -8.76, -2.57, 3.09));
	v_vtxOut *= compare_bvec4(u_var3.m2[3].m1[1].m0, bvec4(true, false, false, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[3].m1[1].m1, ivec2(-10, -1));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[1].m2[0], vec4(5.66, -1.86, 4.19, -6.28));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[1].m2[1], vec4(-2.51, -3.10, -9.58, -7.75));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[1].m2[2], vec4(-2.13, 5.21, 8.88, -5.03));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[1].m2[3], vec4(4.13, 8.32, 1.61, 7.93));
	v_vtxOut *= compare_bvec4(u_var3.m2[3].m1[2].m0, bvec4(true, false, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[3].m1[2].m1, ivec2(-9, -10));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[2].m2[0], vec4(3.10, -1.59, 7.54, -9.54));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[2].m2[1], vec4(-3.21, 4.29, -7.99, -0.48));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[2].m2[2], vec4(6.48, 2.35, -3.67, 1.85));
	v_vtxOut *= compare_vec4(u_var3.m2[3].m1[2].m2[3], vec4(2.91, 6.61, -0.59, 4.63));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[3].m2[0], vec2(0.0)), vec4(0.41, 0.62, 0.74, 0.82));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m0, vec4(-9.41, -8.15, 7.13, 4.70));
	v_vtxOut *= compare_bvec4(u_var3.m2[4].m1[0].m0, bvec4(false, true, false, true));
	v_vtxOut *= compare_ivec2(u_var3.m2[4].m1[0].m1, ivec2(-10, 6));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[0].m2[0], vec4(-4.17, 8.82, 5.38, 4.15));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[0].m2[1], vec4(4.66, -2.48, 9.80, -0.37));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[0].m2[2], vec4(-9.21, -1.10, -6.00, -6.71));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[0].m2[3], vec4(9.79, 6.87, 7.43, 8.46));
	v_vtxOut *= compare_bvec4(u_var3.m2[4].m1[1].m0, bvec4(true, false, false, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[4].m1[1].m1, ivec2(10, 1));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[1].m2[0], vec4(-6.57, 8.06, -5.30, 8.39));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[1].m2[1], vec4(3.41, 1.74, -9.74, -5.52));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[1].m2[2], vec4(2.19, 2.91, 4.14, -7.53));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[1].m2[3], vec4(4.99, 0.92, -9.69, 5.17));
	v_vtxOut *= compare_bvec4(u_var3.m2[4].m1[2].m0, bvec4(true, false, true, false));
	v_vtxOut *= compare_ivec2(u_var3.m2[4].m1[2].m1, ivec2(-10, -5));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[2].m2[0], vec4(-4.25, 4.43, -0.85, -8.75));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[2].m2[1], vec4(-9.29, 4.32, 0.47, 1.90));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[2].m2[2], vec4(4.35, 5.79, 9.14, 2.58));
	v_vtxOut *= compare_vec4(u_var3.m2[4].m1[2].m2[3], vec4(-2.48, 1.20, -8.76, -9.20));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[4].m2[0], vec2(0.0)), vec4(0.58, 0.68, 0.48, 0.17));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[0], ivec2(3, -4));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[1], ivec2(-2, -7));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[2], ivec2(-8, 6));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[3], ivec2(5, -5));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[4], ivec2(-2, -9));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[0], vec3(0.0)), vec4(0.06, 0.67, 0.14, 0.48));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[1], vec3(0.0)), vec4(0.76, 0.51, 0.81, 0.65));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[2], vec3(0.0)), vec4(0.76, 0.06, 0.18, 0.91));
	v_vtxOut *= compare_bool(u_var4.m0[0].m2.m0, true);
	v_vtxOut *= compare_mat3(u_var4.m0[0].m2.m1[0], mat3(-8.15, 3.94, -2.38, 2.42, -0.67, 5.38, -9.39, 6.27, -9.88));
	v_vtxOut *= compare_mat3(u_var4.m0[0].m2.m1[1], mat3(-1.13, -8.71, 2.73, 0.93, 4.59, 3.46, 1.34, -4.82, 6.63));
	v_vtxOut *= compare_bvec2(u_var4.m0[0].m3[0], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var4.m0[0].m3[1], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var4.m0[0].m3[2], bvec2(false, false));
	v_vtxOut *= compare_ivec2(u_var4.m0[1].m0[0], ivec2(2, -5));
	v_vtxOut *= compare_ivec2(u_var4.m0[1].m0[1], ivec2(3, 7));
	v_vtxOut *= compare_ivec2(u_var4.m0[1].m0[2], ivec2(-2, 7));
	v_vtxOut *= compare_ivec2(u_var4.m0[1].m0[3], ivec2(-1, 1));
	v_vtxOut *= compare_ivec2(u_var4.m0[1].m0[4], ivec2(10, 7));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[0], vec3(0.0)), vec4(0.53, 0.67, 0.47, 0.03));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[1], vec3(0.0)), vec4(0.04, 0.34, 0.32, 0.04));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[2], vec3(0.0)), vec4(0.10, 0.49, 0.96, 0.37));
	v_vtxOut *= compare_bool(u_var4.m0[1].m2.m0, false);
	v_vtxOut *= compare_mat3(u_var4.m0[1].m2.m1[0], mat3(-0.34, -7.47, 1.10, -3.98, 7.22, -9.63, -6.94, 1.18, -4.11));
	v_vtxOut *= compare_mat3(u_var4.m0[1].m2.m1[1], mat3(-2.88, -2.40, 9.85, -9.56, 7.91, -6.32, -4.17, 9.70, -3.07));
	v_vtxOut *= compare_bvec2(u_var4.m0[1].m3[0], bvec2(true, true));
	v_vtxOut *= compare_bvec2(u_var4.m0[1].m3[1], bvec2(true, true));
	v_vtxOut *= compare_bvec2(u_var4.m0[1].m3[2], bvec2(false, true));
	v_vtxOut *= compare_bvec3(u_var4.m1, bvec3(true, true, false));
	v_vtxOut *= compare_mat2(u_var4.m2[0], mat2(-6.83, -0.25, 2.21, -8.36));
	v_vtxOut *= compare_mat2(u_var4.m2[1], mat2(-4.93, 5.54, -8.07, 9.49));
	v_vtxOut *= compare_mat2(u_var4.m2[2], mat2(-5.41, 2.96, -0.50, -6.48));
	v_vtxOut *= compare_mat2(u_var4.m2[3], mat2(-2.83, -2.17, -6.24, -5.88));
}
