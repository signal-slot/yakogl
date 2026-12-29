varying mediump float v_vtxOut;

struct structType0
{
	bvec2 m0;
	mediump int m1;
	mediump mat4 m2;
	mediump vec4 m3[2];
};
struct structType1
{
	bvec4 m0;
	mediump vec2 m1;
	mediump samplerCube m2;
	mediump ivec3 m3;
};
struct structType2
{
	bvec4 m0[5];
	mediump float m1[4];
};
uniform mediump ivec3 u_var0;
uniform structType0 u_var1;
uniform structType1 u_var2;
uniform structType2 u_var3;
uniform mediump vec2 u_var4[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_ivec3(u_var0, ivec3(3, -9, -10));
	result *= compare_bvec2(u_var1.m0, bvec2(true, false));
	result *= compare_int(u_var1.m1, 8);
	result *= compare_mat4(u_var1.m2, mat4(9.55, 7.37, -7.34, 5.27, -7.59, -5.15, -6.13, 1.40, 1.24, -3.62, 5.83, -4.71, -1.16, -5.09, 3.93, -5.80));
	result *= compare_vec4(u_var1.m3[0], vec4(-4.35, -6.17, -3.23, 3.24));
	result *= compare_vec4(u_var1.m3[1], vec4(8.60, 2.51, 4.73, 6.88));
	result *= compare_bvec4(u_var2.m0, bvec4(true, true, true, false));
	result *= compare_vec2(u_var2.m1, vec2(5.38, -6.20));
	result *= compare_vec4(textureCube(u_var2.m2, vec3(0.0)), vec4(0.97, 0.07, 0.19, 0.53));
	result *= compare_ivec3(u_var2.m3, ivec3(-10, 2, -1));
	result *= compare_bvec4(u_var3.m0[0], bvec4(false, true, true, false));
	result *= compare_bvec4(u_var3.m0[1], bvec4(false, true, false, false));
	result *= compare_bvec4(u_var3.m0[2], bvec4(false, false, false, true));
	result *= compare_bvec4(u_var3.m0[3], bvec4(false, true, false, true));
	result *= compare_bvec4(u_var3.m0[4], bvec4(true, true, false, false));
	result *= compare_float(u_var3.m1[0], 4.15);
	result *= compare_float(u_var3.m1[1], 0.27);
	result *= compare_float(u_var3.m1[2], -6.66);
	result *= compare_float(u_var3.m1[3], 4.95);
	result *= compare_vec2(u_var4[0], vec2(-4.83, 4.54));
	result *= compare_vec2(u_var4[1], vec2(4.16, 5.98));
	result *= compare_vec2(u_var4[2], vec2(-7.32, -9.98));
    gl_FragColor = vec4(result, result, result, 1.0);
}
