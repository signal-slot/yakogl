varying mediump float v_vtxOut;

struct subSubStructType
{
	bool mss0;
	bvec4 mss1;
};
struct subStructType
{
	bvec4 ms0;
	bool ms1[2];
	subSubStructType ms2[2];
};
struct structType
{
	bool m0;
	subStructType m1;
	bvec4 m2;
};
uniform structType u_var;

mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_bool(u_var.m0, false);
	result *= compare_bvec4(u_var.m1.ms0, bvec4(false, false, false, false));
	result *= compare_bool(u_var.m1.ms1[0], false);
	result *= compare_bool(u_var.m1.ms1[1], false);
	result *= compare_bool(u_var.m1.ms2[0].mss0, false);
	result *= compare_bvec4(u_var.m1.ms2[0].mss1, bvec4(false, false, false, false));
	result *= compare_bool(u_var.m1.ms2[1].mss0, false);
	result *= compare_bvec4(u_var.m1.ms2[1].mss1, bvec4(false, false, false, false));
	result *= compare_bvec4(u_var.m2, bvec4(false, false, false, false));
    gl_FragColor = vec4(result, result, result, 1.0);
}
