varying mediump float v_vtxOut;

struct structType0
{
	bvec2 m0;
	bool m1[4];
	mediump float m2;
	bool m3;
};
struct structType2
{
	mediump vec4 m0;
	mediump samplerCube m1;
	mediump vec4 m2;
	mediump mat4 m3;
};
struct structType1
{
	bvec2 m0;
	structType2 m1;
	bvec2 m2;
	bvec4 m3[1];
};
uniform structType0 u_var0;
uniform mediump vec3 u_var1;
uniform mediump mat3 u_var2[1];
uniform structType1 u_var3;
uniform mediump ivec4 u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_bvec2(u_var0.m0, bvec2(true, true));
	// UNUSED: u_var0.m1[0]
	// UNUSED: u_var0.m1[1]
	result *= compare_bool(u_var0.m1[2], true);
	// UNUSED: u_var0.m1[3]
	result *= compare_float(u_var0.m2, -6.13);
	result *= compare_bool(u_var0.m3, false);
	result *= compare_vec3(u_var1, vec3(-1.93, 3.27, 2.66));
	result *= compare_mat3(u_var2[0], mat3(-9.99, 7.91, -5.63, -6.00, 8.87, -2.86, 4.21, 6.18, 7.94));
	result *= compare_bvec2(u_var3.m0, bvec2(false, true));
	result *= compare_vec4(u_var3.m1.m0, vec4(9.69, 1.84, -4.75, -3.26));
	result *= compare_vec4(textureCube(u_var3.m1.m1, vec3(0.0)), vec4(0.35, 0.63, 0.13, 0.84));
	result *= compare_vec4(u_var3.m1.m2, vec4(6.12, 9.96, 1.87, -1.30));
	result *= compare_mat4(u_var3.m1.m3, mat4(-3.31, 7.82, 1.33, -7.76, -0.38, 2.50, 7.33, 5.86, -8.27, 8.87, -2.65, -8.15, -7.72, -6.85, 5.55, -2.89));
	result *= compare_bvec2(u_var3.m2, bvec2(true, true));
	result *= compare_bvec4(u_var3.m3[0], bvec4(false, true, true, true));
	result *= compare_ivec4(u_var4, ivec4(-10, -5, 4, 4));
    gl_FragColor = vec4(result, result, result, 1.0);
}
