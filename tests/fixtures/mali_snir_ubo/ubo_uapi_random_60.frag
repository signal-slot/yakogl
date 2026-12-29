varying mediump float v_vtxOut;

struct structType2
{
	bvec3 m0[3];
	mediump mat4 m1[3];
	mediump sampler2D m2[5];
	mediump int m3;
};
struct structType1
{
	mediump vec2 m0;
	structType2 m1;
	mediump vec2 m2[3];
	bvec3 m3;
};
struct structType0
{
	structType1 m0;
	bvec2 m1;
	mediump vec2 m2;
	mediump mat4 m3[1];
};
uniform mediump vec4 u_var0[4];
uniform mediump vec2 u_var1[5];
uniform structType0 u_var2[3];
uniform mediump mat3 u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	// UNUSED: u_var0[0]
	// UNUSED: u_var0[1]
	result *= compare_vec4(u_var0[2], vec4(-3.92, -4.02, 6.30, -8.38));
	// UNUSED: u_var0[3]
	// UNUSED: u_var1[0]
	// UNUSED: u_var1[1]
	result *= compare_vec2(u_var1[2], vec2(-5.77, -3.18));
	// UNUSED: u_var1[3]
	// UNUSED: u_var1[4]
	// UNUSED: u_var2[0].m0.m0
	// UNUSED: u_var2[0].m0.m1.m0[0]
	// UNUSED: u_var2[0].m0.m1.m0[1]
	// UNUSED: u_var2[0].m0.m1.m0[2]
	// UNUSED: u_var2[0].m0.m1.m1[0]
	// UNUSED: u_var2[0].m0.m1.m1[1]
	// UNUSED: u_var2[0].m0.m1.m1[2]
	// UNUSED: u_var2[0].m0.m1.m2[0]
	// UNUSED: u_var2[0].m0.m1.m2[1]
	// UNUSED: u_var2[0].m0.m1.m2[2]
	// UNUSED: u_var2[0].m0.m1.m2[3]
	// UNUSED: u_var2[0].m0.m1.m2[4]
	// UNUSED: u_var2[0].m0.m1.m3
	// UNUSED: u_var2[0].m0.m2[0]
	// UNUSED: u_var2[0].m0.m2[1]
	// UNUSED: u_var2[0].m0.m2[2]
	// UNUSED: u_var2[0].m0.m3
	// UNUSED: u_var2[0].m1
	// UNUSED: u_var2[0].m2
	// UNUSED: u_var2[0].m3[0]
	// UNUSED: u_var2[1].m0.m0
	// UNUSED: u_var2[1].m0.m1.m0[0]
	// UNUSED: u_var2[1].m0.m1.m0[1]
	// UNUSED: u_var2[1].m0.m1.m0[2]
	// UNUSED: u_var2[1].m0.m1.m1[0]
	// UNUSED: u_var2[1].m0.m1.m1[1]
	// UNUSED: u_var2[1].m0.m1.m1[2]
	// UNUSED: u_var2[1].m0.m1.m2[0]
	// UNUSED: u_var2[1].m0.m1.m2[1]
	// UNUSED: u_var2[1].m0.m1.m2[2]
	// UNUSED: u_var2[1].m0.m1.m2[3]
	// UNUSED: u_var2[1].m0.m1.m2[4]
	// UNUSED: u_var2[1].m0.m1.m3
	// UNUSED: u_var2[1].m0.m2[0]
	// UNUSED: u_var2[1].m0.m2[1]
	// UNUSED: u_var2[1].m0.m2[2]
	// UNUSED: u_var2[1].m0.m3
	// UNUSED: u_var2[1].m1
	// UNUSED: u_var2[1].m2
	// UNUSED: u_var2[1].m3[0]
	// UNUSED: u_var2[2].m0.m0
	// UNUSED: u_var2[2].m0.m1.m0[0]
	// UNUSED: u_var2[2].m0.m1.m0[1]
	// UNUSED: u_var2[2].m0.m1.m0[2]
	// UNUSED: u_var2[2].m0.m1.m1[0]
	// UNUSED: u_var2[2].m0.m1.m1[1]
	// UNUSED: u_var2[2].m0.m1.m1[2]
	// UNUSED: u_var2[2].m0.m1.m2[0]
	// UNUSED: u_var2[2].m0.m1.m2[1]
	// UNUSED: u_var2[2].m0.m1.m2[2]
	// UNUSED: u_var2[2].m0.m1.m2[3]
	// UNUSED: u_var2[2].m0.m1.m2[4]
	// UNUSED: u_var2[2].m0.m1.m3
	// UNUSED: u_var2[2].m0.m2[0]
	// UNUSED: u_var2[2].m0.m2[1]
	// UNUSED: u_var2[2].m0.m2[2]
	// UNUSED: u_var2[2].m0.m3
	// UNUSED: u_var2[2].m1
	// UNUSED: u_var2[2].m2
	// UNUSED: u_var2[2].m3[0]
	// UNUSED: u_var3
    gl_FragColor = vec4(result, result, result, 1.0);
}
