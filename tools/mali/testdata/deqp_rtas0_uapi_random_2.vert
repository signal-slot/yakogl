attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	bvec4 m0;
};
struct structType3
{
	bool m0[4];
	mediump ivec2 m1[1];
};
struct structType2
{
	structType3 m0;
	mediump mat3 m1[1];
	mediump float m2;
	bvec2 m3;
	mediump ivec3 m4;
};
struct structType1
{
	bool m0;
	mediump ivec4 m1;
	mediump vec3 m2[5];
	structType2 m3[3];
};
uniform structType0 u_var0;
uniform mediump float u_var1;
uniform mediump mat2 u_var2[1];
uniform structType1 u_var3[2];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec4(u_var0.m0, bvec4(false, false, false, false));
	v_vtxOut *= compare_float(u_var1, 0.00);
	v_vtxOut *= compare_mat2(u_var2[0], mat2(0.00, 0.00, 0.00, 0.00));
	// UNUSED: u_var3[0].m0
	// UNUSED: u_var3[0].m1
	// UNUSED: u_var3[0].m2[0]
	// UNUSED: u_var3[0].m2[1]
	// UNUSED: u_var3[0].m2[2]
	// UNUSED: u_var3[0].m2[3]
	// UNUSED: u_var3[0].m2[4]
	// UNUSED: u_var3[0].m3[0].m0.m0[0]
	// UNUSED: u_var3[0].m3[0].m0.m0[1]
	// UNUSED: u_var3[0].m3[0].m0.m0[2]
	// UNUSED: u_var3[0].m3[0].m0.m0[3]
	// UNUSED: u_var3[0].m3[0].m0.m1[0]
	// UNUSED: u_var3[0].m3[0].m1[0]
	// UNUSED: u_var3[0].m3[0].m2
	// UNUSED: u_var3[0].m3[0].m3
	// UNUSED: u_var3[0].m3[0].m4
	// UNUSED: u_var3[0].m3[1].m0.m0[0]
	// UNUSED: u_var3[0].m3[1].m0.m0[1]
	// UNUSED: u_var3[0].m3[1].m0.m0[2]
	// UNUSED: u_var3[0].m3[1].m0.m0[3]
	// UNUSED: u_var3[0].m3[1].m0.m1[0]
	// UNUSED: u_var3[0].m3[1].m1[0]
	// UNUSED: u_var3[0].m3[1].m2
	// UNUSED: u_var3[0].m3[1].m3
	// UNUSED: u_var3[0].m3[1].m4
	// UNUSED: u_var3[0].m3[2].m0.m0[0]
	// UNUSED: u_var3[0].m3[2].m0.m0[1]
	// UNUSED: u_var3[0].m3[2].m0.m0[2]
	// UNUSED: u_var3[0].m3[2].m0.m0[3]
	// UNUSED: u_var3[0].m3[2].m0.m1[0]
	// UNUSED: u_var3[0].m3[2].m1[0]
	// UNUSED: u_var3[0].m3[2].m2
	// UNUSED: u_var3[0].m3[2].m3
	// UNUSED: u_var3[0].m3[2].m4
	v_vtxOut *= compare_bool(u_var3[1].m0, false);
	v_vtxOut *= compare_ivec4(u_var3[1].m1, ivec4(0, 0, 0, 0));
	// UNUSED: u_var3[1].m2[0]
	// UNUSED: u_var3[1].m2[1]
	v_vtxOut *= compare_vec3(u_var3[1].m2[2], vec3(0.00, 0.00, 0.00));
	// UNUSED: u_var3[1].m2[3]
	// UNUSED: u_var3[1].m2[4]
	// UNUSED: u_var3[1].m3[0].m0.m0[0]
	// UNUSED: u_var3[1].m3[0].m0.m0[1]
	// UNUSED: u_var3[1].m3[0].m0.m0[2]
	// UNUSED: u_var3[1].m3[0].m0.m0[3]
	// UNUSED: u_var3[1].m3[0].m0.m1[0]
	// UNUSED: u_var3[1].m3[0].m1[0]
	// UNUSED: u_var3[1].m3[0].m2
	// UNUSED: u_var3[1].m3[0].m3
	// UNUSED: u_var3[1].m3[0].m4
	// UNUSED: u_var3[1].m3[1].m0.m0[0]
	// UNUSED: u_var3[1].m3[1].m0.m0[1]
	v_vtxOut *= compare_bool(u_var3[1].m3[1].m0.m0[2], false);
	// UNUSED: u_var3[1].m3[1].m0.m0[3]
	v_vtxOut *= compare_ivec2(u_var3[1].m3[1].m0.m1[0], ivec2(0, 0));
	v_vtxOut *= compare_mat3(u_var3[1].m3[1].m1[0], mat3(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_float(u_var3[1].m3[1].m2, 0.00);
	v_vtxOut *= compare_bvec2(u_var3[1].m3[1].m3, bvec2(false, false));
	v_vtxOut *= compare_ivec3(u_var3[1].m3[1].m4, ivec3(0, 0, 0));
	// UNUSED: u_var3[1].m3[2].m0.m0[0]
	// UNUSED: u_var3[1].m3[2].m0.m0[1]
	// UNUSED: u_var3[1].m3[2].m0.m0[2]
	// UNUSED: u_var3[1].m3[2].m0.m0[3]
	// UNUSED: u_var3[1].m3[2].m0.m1[0]
	// UNUSED: u_var3[1].m3[2].m1[0]
	// UNUSED: u_var3[1].m3[2].m2
	// UNUSED: u_var3[1].m3[2].m3
	// UNUSED: u_var3[1].m3[2].m4
}
