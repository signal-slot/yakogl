varying mediump float v_vtxOut;

struct structType0
{
	mediump vec4 m0[2];
	mediump mat3 m1;
};
struct structType3
{
	mediump ivec4 m0;
	bvec2 m1;
};
struct structType2
{
	structType3 m0[4];
	mediump float m1;
};
struct structType1
{
	structType2 m0;
};
uniform structType0 u_var0;
uniform bvec3 u_var1[2];
uniform structType1 u_var2;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_vec4(u_var0.m0[0], vec4(-3.17, 5.32, -0.53, -3.80));
	// UNUSED: u_var0.m0[1]
	result *= compare_mat3(u_var0.m1, mat3(-4.36, -9.90, 3.43, -8.49, -6.66, 1.56, 7.76, -8.93, -7.98));
	// UNUSED: u_var1[0]
	result *= compare_bvec3(u_var1[1], bvec3(false, false, true));
	// UNUSED: u_var2.m0.m0[0].m0
	// UNUSED: u_var2.m0.m0[0].m1
	// UNUSED: u_var2.m0.m0[1].m0
	// UNUSED: u_var2.m0.m0[1].m1
	// UNUSED: u_var2.m0.m0[2].m0
	// UNUSED: u_var2.m0.m0[2].m1
	// UNUSED: u_var2.m0.m0[3].m0
	// UNUSED: u_var2.m0.m0[3].m1
	// UNUSED: u_var2.m0.m1
    gl_FragColor = vec4(result, result, result, 1.0);
}
