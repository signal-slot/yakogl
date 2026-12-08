attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType2
{
	mediump mat2 m0[1];
	mediump ivec4 m1;
	bvec4 m2;
};
struct structType3
{
	mediump int m0;
	mediump float m1;
};
struct structType1
{
	mediump mat2 m0;
	mediump sampler2D m1;
	structType2 m2;
	structType3 m3[2];
	bvec4 m4;
};
struct structType0
{
	mediump sampler2D m0;
	mediump ivec4 m1[3];
	structType1 m2;
	mediump ivec3 m3[3];
};
uniform mediump vec3 u_var0[4];
uniform mediump vec3 u_var1;
uniform structType0 u_var2;
uniform mediump samplerCube u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	// UNUSED: u_var0[0]
	// UNUSED: u_var0[1]
	v_vtxOut *= compare_vec3(u_var0[2], vec3(0.00, 0.00, 0.00));
	// UNUSED: u_var0[3]
	v_vtxOut *= compare_vec3(u_var1, vec3(0.00, 0.00, 0.00));
	// UNUSED: u_var2.m0
	// UNUSED: u_var2.m1[0]
	// UNUSED: u_var2.m1[1]
	// UNUSED: u_var2.m1[2]
	// UNUSED: u_var2.m2.m0
	v_vtxOut *= compare_vec4(texture2D(u_var2.m2.m1, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var2.m2.m2.m0[0]
	v_vtxOut *= compare_ivec4(u_var2.m2.m2.m1, ivec4(0, 0, 0, 0));
	// UNUSED: u_var2.m2.m2.m2
	// UNUSED: u_var2.m2.m3[0].m0
	// UNUSED: u_var2.m2.m3[0].m1
	v_vtxOut *= compare_int(u_var2.m2.m3[1].m0, 0);
	// UNUSED: u_var2.m2.m3[1].m1
	v_vtxOut *= compare_bvec4(u_var2.m2.m4, bvec4(false, false, false, false));
	// UNUSED: u_var2.m3[0]
	v_vtxOut *= compare_ivec3(u_var2.m3[1], ivec3(0, 0, 0));
	// UNUSED: u_var2.m3[2]
	v_vtxOut *= compare_vec4(textureCube(u_var3, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
}
