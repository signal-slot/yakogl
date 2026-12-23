varying mediump float v_vtxOut;

struct subSubStructType
{
	mediump int mss0;
	mediump ivec4 mss1;
};
struct subStructType
{
	mediump ivec4 ms0;
	mediump int ms1[2];
	subSubStructType ms2[2];
};
struct structType
{
	mediump int m0;
	subStructType m1;
	mediump ivec4 m2;
};
uniform structType u_var;

mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_int(u_var.m0, 0);
	result *= compare_ivec4(u_var.m1.ms0, ivec4(0, 0, 0, 0));
	result *= compare_int(u_var.m1.ms1[0], 0);
	result *= compare_int(u_var.m1.ms1[1], 0);
	result *= compare_int(u_var.m1.ms2[0].mss0, 0);
	result *= compare_ivec4(u_var.m1.ms2[0].mss1, ivec4(0, 0, 0, 0));
	result *= compare_int(u_var.m1.ms2[1].mss0, 0);
	result *= compare_ivec4(u_var.m1.ms2[1].mss1, ivec4(0, 0, 0, 0));
	result *= compare_ivec4(u_var.m2, ivec4(0, 0, 0, 0));
    gl_FragColor = vec4(result, result, result, 1.0);
}
