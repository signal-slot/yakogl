varying mediump float v_vtxOut;

struct subSubStructType_0
{
	mediump float mss0;
	mediump vec4 mss1;
};
struct subStructType_0
{
	mediump vec4 ms0;
	mediump float ms1[2];
	subSubStructType_0 ms2[2];
};
struct structType_0
{
	mediump float m0;
	subStructType_0 m1;
	mediump vec4 m2;
};
struct subSubStructType_1
{
	mediump int mss0;
	mediump ivec4 mss1;
};
struct subStructType_1
{
	mediump ivec4 ms0;
	mediump int ms1[2];
	subSubStructType_1 ms2[2];
};
struct structType_1
{
	mediump int m0;
	subStructType_1 m1;
	mediump ivec4 m2;
};
struct subSubStructType_2
{
	bvec4 mss0;
	bool mss1;
};
struct subStructType_2
{
	bool ms0;
	bvec4 ms1[2];
	subSubStructType_2 ms2[2];
};
struct structType_2
{
	bvec4 m0;
	subStructType_2 m1;
	bool m2;
};
uniform structType_0 u_var_0;
uniform structType_1 u_var_1;
uniform structType_2 u_var_2;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_float(u_var_0.m0, -7.60);
	result *= compare_vec4(u_var_0.m1.ms0, vec4(9.28, 0.42, 5.84, 2.85));
	result *= compare_float(u_var_0.m1.ms1[0], -0.22);
	result *= compare_float(u_var_0.m1.ms1[1], 1.29);
	result *= compare_float(u_var_0.m1.ms2[0].mss0, 6.59);
	result *= compare_vec4(u_var_0.m1.ms2[0].mss1, vec4(5.69, 3.64, -9.09, -3.01));
	result *= compare_float(u_var_0.m1.ms2[1].mss0, 4.74);
	result *= compare_vec4(u_var_0.m1.ms2[1].mss1, vec4(-5.23, -2.85, -5.70, 7.85));
	result *= compare_vec4(u_var_0.m2, vec4(-9.61, 6.85, -8.04, 0.85));
	result *= compare_int(u_var_1.m0, -7);
	result *= compare_ivec4(u_var_1.m1.ms0, ivec4(2, 7, 5, 9));
	result *= compare_int(u_var_1.m1.ms1[0], -1);
	result *= compare_int(u_var_1.m1.ms1[1], 6);
	result *= compare_int(u_var_1.m1.ms2[0].mss0, 7);
	result *= compare_ivec4(u_var_1.m1.ms2[0].mss1, ivec4(-9, 7, -5, -7));
	result *= compare_int(u_var_1.m1.ms2[1].mss0, -2);
	result *= compare_ivec4(u_var_1.m1.ms2[1].mss1, ivec4(-4, -1, -8, 2));
	result *= compare_ivec4(u_var_1.m2, ivec4(0, 0, 2, -2));
	result *= compare_bvec4(u_var_2.m0, bvec4(false, true, false, true));
	result *= compare_bool(u_var_2.m1.ms0, true);
	result *= compare_bvec4(u_var_2.m1.ms1[0], bvec4(false, false, false, true));
	result *= compare_bvec4(u_var_2.m1.ms1[1], bvec4(true, false, true, true));
	result *= compare_bvec4(u_var_2.m1.ms2[0].mss0, bvec4(false, false, false, false));
	result *= compare_bool(u_var_2.m1.ms2[0].mss1, true);
	result *= compare_bvec4(u_var_2.m1.ms2[1].mss0, bvec4(true, false, false, false));
	result *= compare_bool(u_var_2.m1.ms2[1].mss1, true);
	result *= compare_bool(u_var_2.m2, false);
    gl_FragColor = vec4(result, result, result, 1.0);
}
