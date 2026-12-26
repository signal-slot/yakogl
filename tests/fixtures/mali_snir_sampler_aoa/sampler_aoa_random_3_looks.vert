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
	v_vtxOut *= compare_vec4(texture2D(u_var3.m0, vec2(0.0)), vec4(0.19, 0.80, 0.41, 0.72));
	v_vtxOut *= compare_bvec3(u_var3.m1[0].m0, bvec3(true, true, false));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[0].m2[0], vec2(0.0)), vec4(0.03, 0.10, 0.23, 0.47));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[1].m2[0], vec2(0.0)), vec4(0.53, 0.08, 0.96, 0.41));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[2].m2[0], vec2(0.0)), vec4(0.09, 0.39, 0.18, 0.50));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[3].m2[0], vec2(0.0)), vec4(0.41, 0.62, 0.74, 0.82));
	v_vtxOut *= compare_vec4(texture2D(u_var3.m2[4].m2[0], vec2(0.0)), vec4(0.58, 0.68, 0.48, 0.17));
	v_vtxOut *= compare_ivec2(u_var4.m0[0].m0[0], ivec2(3, -4));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[0], vec3(0.0)), vec4(0.06, 0.67, 0.14, 0.48));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[1], vec3(0.0)), vec4(0.76, 0.51, 0.81, 0.65));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[0].m1[2], vec3(0.0)), vec4(0.76, 0.06, 0.18, 0.91));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[0], vec3(0.0)), vec4(0.53, 0.67, 0.47, 0.03));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[1], vec3(0.0)), vec4(0.04, 0.34, 0.32, 0.04));
	v_vtxOut *= compare_vec4(textureCube(u_var4.m0[1].m1[2], vec3(0.0)), vec4(0.10, 0.49, 0.96, 0.37));
}
