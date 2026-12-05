attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType2
{
	mediump ivec2 m0[1];
	mediump ivec2 m1[4];
	mediump ivec2 m2;
	mediump sampler2D m3;
	mediump ivec3 m4;
};
struct structType3
{
	mediump vec2 m0[5];
	mediump sampler2D m1;
	bool m2;
	mediump ivec3 m3[5];
	bvec3 m4[4];
};
struct structType1
{
	structType2 m0;
	structType3 m1;
	bvec3 m2[1];
};
struct structType0
{
	bvec4 m0;
	mediump ivec2 m1;
	structType1 m2;
};
uniform bvec4 u_var0;
uniform structType0 u_var1[5];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_bvec4(u_var0, bvec4(false, false, false, false));
	// UNUSED: u_var1[0].m0
	// UNUSED: u_var1[0].m1
	// UNUSED: u_var1[0].m2.m0.m0[0]
	// UNUSED: u_var1[0].m2.m0.m1[0]
	// UNUSED: u_var1[0].m2.m0.m1[1]
	// UNUSED: u_var1[0].m2.m0.m1[2]
	// UNUSED: u_var1[0].m2.m0.m1[3]
	// UNUSED: u_var1[0].m2.m0.m2
	// UNUSED: u_var1[0].m2.m0.m3
	// UNUSED: u_var1[0].m2.m0.m4
	// UNUSED: u_var1[0].m2.m1.m0[0]
	// UNUSED: u_var1[0].m2.m1.m0[1]
	// UNUSED: u_var1[0].m2.m1.m0[2]
	// UNUSED: u_var1[0].m2.m1.m0[3]
	// UNUSED: u_var1[0].m2.m1.m0[4]
	// UNUSED: u_var1[0].m2.m1.m1
	// UNUSED: u_var1[0].m2.m1.m2
	// UNUSED: u_var1[0].m2.m1.m3[0]
	// UNUSED: u_var1[0].m2.m1.m3[1]
	// UNUSED: u_var1[0].m2.m1.m3[2]
	// UNUSED: u_var1[0].m2.m1.m3[3]
	// UNUSED: u_var1[0].m2.m1.m3[4]
	// UNUSED: u_var1[0].m2.m1.m4[0]
	// UNUSED: u_var1[0].m2.m1.m4[1]
	// UNUSED: u_var1[0].m2.m1.m4[2]
	// UNUSED: u_var1[0].m2.m1.m4[3]
	// UNUSED: u_var1[0].m2.m2[0]
	v_vtxOut *= compare_bvec4(u_var1[1].m0, bvec4(false, false, false, false));
	// UNUSED: u_var1[1].m1
	v_vtxOut *= compare_ivec2(u_var1[1].m2.m0.m0[0], ivec2(0, 0));
	// UNUSED: u_var1[1].m2.m0.m1[0]
	v_vtxOut *= compare_ivec2(u_var1[1].m2.m0.m1[1], ivec2(0, 0));
	// UNUSED: u_var1[1].m2.m0.m1[2]
	v_vtxOut *= compare_ivec2(u_var1[1].m2.m0.m1[3], ivec2(0, 0));
	// UNUSED: u_var1[1].m2.m0.m2
	v_vtxOut *= compare_vec4(texture2D(u_var1[1].m2.m0.m3, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var1[1].m2.m0.m4
	v_vtxOut *= compare_vec2(u_var1[1].m2.m1.m0[0], vec2(0.00, 0.00));
	// UNUSED: u_var1[1].m2.m1.m0[1]
	v_vtxOut *= compare_vec2(u_var1[1].m2.m1.m0[2], vec2(0.00, 0.00));
	// UNUSED: u_var1[1].m2.m1.m0[3]
	v_vtxOut *= compare_vec2(u_var1[1].m2.m1.m0[4], vec2(0.00, 0.00));
	// UNUSED: u_var1[1].m2.m1.m1
	v_vtxOut *= compare_bool(u_var1[1].m2.m1.m2, false);
	// UNUSED: u_var1[1].m2.m1.m3[0]
	v_vtxOut *= compare_ivec3(u_var1[1].m2.m1.m3[1], ivec3(0, 0, 0));
	// UNUSED: u_var1[1].m2.m1.m3[2]
	v_vtxOut *= compare_ivec3(u_var1[1].m2.m1.m3[3], ivec3(0, 0, 0));
	// UNUSED: u_var1[1].m2.m1.m3[4]
	v_vtxOut *= compare_bvec3(u_var1[1].m2.m1.m4[0], bvec3(false, false, false));
	// UNUSED: u_var1[1].m2.m1.m4[1]
	v_vtxOut *= compare_bvec3(u_var1[1].m2.m1.m4[2], bvec3(false, false, false));
	// UNUSED: u_var1[1].m2.m1.m4[3]
	v_vtxOut *= compare_bvec3(u_var1[1].m2.m2[0], bvec3(false, false, false));
	// UNUSED: u_var1[2].m0
	// UNUSED: u_var1[2].m1
	// UNUSED: u_var1[2].m2.m0.m0[0]
	// UNUSED: u_var1[2].m2.m0.m1[0]
	// UNUSED: u_var1[2].m2.m0.m1[1]
	// UNUSED: u_var1[2].m2.m0.m1[2]
	// UNUSED: u_var1[2].m2.m0.m1[3]
	// UNUSED: u_var1[2].m2.m0.m2
	// UNUSED: u_var1[2].m2.m0.m3
	// UNUSED: u_var1[2].m2.m0.m4
	// UNUSED: u_var1[2].m2.m1.m0[0]
	// UNUSED: u_var1[2].m2.m1.m0[1]
	// UNUSED: u_var1[2].m2.m1.m0[2]
	// UNUSED: u_var1[2].m2.m1.m0[3]
	// UNUSED: u_var1[2].m2.m1.m0[4]
	// UNUSED: u_var1[2].m2.m1.m1
	// UNUSED: u_var1[2].m2.m1.m2
	// UNUSED: u_var1[2].m2.m1.m3[0]
	// UNUSED: u_var1[2].m2.m1.m3[1]
	// UNUSED: u_var1[2].m2.m1.m3[2]
	// UNUSED: u_var1[2].m2.m1.m3[3]
	// UNUSED: u_var1[2].m2.m1.m3[4]
	// UNUSED: u_var1[2].m2.m1.m4[0]
	// UNUSED: u_var1[2].m2.m1.m4[1]
	// UNUSED: u_var1[2].m2.m1.m4[2]
	// UNUSED: u_var1[2].m2.m1.m4[3]
	// UNUSED: u_var1[2].m2.m2[0]
	v_vtxOut *= compare_bvec4(u_var1[3].m0, bvec4(false, false, false, false));
	// UNUSED: u_var1[3].m1
	v_vtxOut *= compare_ivec2(u_var1[3].m2.m0.m0[0], ivec2(0, 0));
	// UNUSED: u_var1[3].m2.m0.m1[0]
	v_vtxOut *= compare_ivec2(u_var1[3].m2.m0.m1[1], ivec2(0, 0));
	// UNUSED: u_var1[3].m2.m0.m1[2]
	v_vtxOut *= compare_ivec2(u_var1[3].m2.m0.m1[3], ivec2(0, 0));
	// UNUSED: u_var1[3].m2.m0.m2
	v_vtxOut *= compare_vec4(texture2D(u_var1[3].m2.m0.m3, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var1[3].m2.m0.m4
	v_vtxOut *= compare_vec2(u_var1[3].m2.m1.m0[0], vec2(0.00, 0.00));
	// UNUSED: u_var1[3].m2.m1.m0[1]
	v_vtxOut *= compare_vec2(u_var1[3].m2.m1.m0[2], vec2(0.00, 0.00));
	// UNUSED: u_var1[3].m2.m1.m0[3]
	v_vtxOut *= compare_vec2(u_var1[3].m2.m1.m0[4], vec2(0.00, 0.00));
	// UNUSED: u_var1[3].m2.m1.m1
	v_vtxOut *= compare_bool(u_var1[3].m2.m1.m2, false);
	// UNUSED: u_var1[3].m2.m1.m3[0]
	v_vtxOut *= compare_ivec3(u_var1[3].m2.m1.m3[1], ivec3(0, 0, 0));
	// UNUSED: u_var1[3].m2.m1.m3[2]
	v_vtxOut *= compare_ivec3(u_var1[3].m2.m1.m3[3], ivec3(0, 0, 0));
	// UNUSED: u_var1[3].m2.m1.m3[4]
	v_vtxOut *= compare_bvec3(u_var1[3].m2.m1.m4[0], bvec3(false, false, false));
	// UNUSED: u_var1[3].m2.m1.m4[1]
	v_vtxOut *= compare_bvec3(u_var1[3].m2.m1.m4[2], bvec3(false, false, false));
	// UNUSED: u_var1[3].m2.m1.m4[3]
	v_vtxOut *= compare_bvec3(u_var1[3].m2.m2[0], bvec3(false, false, false));
	// UNUSED: u_var1[4].m0
	// UNUSED: u_var1[4].m1
	// UNUSED: u_var1[4].m2.m0.m0[0]
	// UNUSED: u_var1[4].m2.m0.m1[0]
	// UNUSED: u_var1[4].m2.m0.m1[1]
	// UNUSED: u_var1[4].m2.m0.m1[2]
	// UNUSED: u_var1[4].m2.m0.m1[3]
	// UNUSED: u_var1[4].m2.m0.m2
	// UNUSED: u_var1[4].m2.m0.m3
	// UNUSED: u_var1[4].m2.m0.m4
	// UNUSED: u_var1[4].m2.m1.m0[0]
	// UNUSED: u_var1[4].m2.m1.m0[1]
	// UNUSED: u_var1[4].m2.m1.m0[2]
	// UNUSED: u_var1[4].m2.m1.m0[3]
	// UNUSED: u_var1[4].m2.m1.m0[4]
	// UNUSED: u_var1[4].m2.m1.m1
	// UNUSED: u_var1[4].m2.m1.m2
	// UNUSED: u_var1[4].m2.m1.m3[0]
	// UNUSED: u_var1[4].m2.m1.m3[1]
	// UNUSED: u_var1[4].m2.m1.m3[2]
	// UNUSED: u_var1[4].m2.m1.m3[3]
	// UNUSED: u_var1[4].m2.m1.m3[4]
	// UNUSED: u_var1[4].m2.m1.m4[0]
	// UNUSED: u_var1[4].m2.m1.m4[1]
	// UNUSED: u_var1[4].m2.m1.m4[2]
	// UNUSED: u_var1[4].m2.m1.m4[3]
	// UNUSED: u_var1[4].m2.m2[0]
}
