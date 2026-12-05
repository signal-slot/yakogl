attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType1
{
	mediump vec2 m0[4];
};
struct structType0
{
	mediump ivec2 m0;
	mediump ivec4 m1;
	structType1 m2[3];
	mediump ivec3 m3[3];
	bvec2 m4;
};
uniform structType0 u_var0;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_ivec2(u_var0.m0, ivec2(-1, 1));
	v_vtxOut *= compare_ivec4(u_var0.m1, ivec4(-5, 8, 5, -8));
	// UNUSED: u_var0.m2[0].m0[0]
	// UNUSED: u_var0.m2[0].m0[1]
	// UNUSED: u_var0.m2[0].m0[2]
	// UNUSED: u_var0.m2[0].m0[3]
	// UNUSED: u_var0.m2[1].m0[0]
	// UNUSED: u_var0.m2[1].m0[1]
	v_vtxOut *= compare_vec2(u_var0.m2[1].m0[2], vec2(-3.13, -0.86));
	// UNUSED: u_var0.m2[1].m0[3]
	// UNUSED: u_var0.m2[2].m0[0]
	// UNUSED: u_var0.m2[2].m0[1]
	// UNUSED: u_var0.m2[2].m0[2]
	// UNUSED: u_var0.m2[2].m0[3]
	// UNUSED: u_var0.m3[0]
	v_vtxOut *= compare_ivec3(u_var0.m3[1], ivec3(-5, 1, -3));
	// UNUSED: u_var0.m3[2]
	v_vtxOut *= compare_bvec2(u_var0.m4, bvec2(true, true));
}
