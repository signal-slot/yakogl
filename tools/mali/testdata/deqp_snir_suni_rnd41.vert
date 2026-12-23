attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump ivec2 m0;
	mediump vec4 m1;
	bvec2 m2;
	mediump samplerCube m3[2];
	mediump vec4 m4;
};
struct structType1
{
	mediump mat4 m0;
};
uniform bvec3 u_var0;
uniform bvec4 u_var1;
uniform structType0 u_var2;
uniform structType1 u_var3;
uniform mediump ivec3 u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec3(u_var0, bvec3(true, false, true));
	// UNUSED: u_var1
	v_vtxOut *= compare_ivec2(u_var2.m0, ivec2(-8, -9));
	// UNUSED: u_var2.m1
	v_vtxOut *= compare_bvec2(u_var2.m2, bvec2(true, false));
	// UNUSED: u_var2.m3[0]
	v_vtxOut *= compare_vec4(textureCube(u_var2.m3[1], vec3(0.0)), vec4(0.85, 0.11, 0.87, 0.48));
	// UNUSED: u_var2.m4
	v_vtxOut *= compare_mat4(u_var3.m0, mat4(4.24, 5.28, -0.38, -9.86, -3.55, -9.93, 8.11, -9.17, -7.25, -1.72, -9.36, -5.03, -7.90, 3.92, -1.15, -0.93));
	// UNUSED: u_var4
}
