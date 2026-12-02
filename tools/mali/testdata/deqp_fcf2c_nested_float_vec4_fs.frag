varying mediump float v_vtxOut;

struct subSubStructType
{
	mediump float mss0;
	mediump vec4 mss1;
};
struct subStructType
{
	mediump vec4 ms0;
	mediump float ms1[2];
	subSubStructType ms2[2];
};
struct structType
{
	mediump float m0;
	subStructType m1;
	mediump vec4 m2;
};
uniform structType u_var;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_float(u_var.m0, 1.34);
	result *= compare_vec4(u_var.m1.ms0, vec4(-1.08, 4.10, -6.68, 2.47));
	result *= compare_float(u_var.m1.ms1[0], 3.52);
	result *= compare_float(u_var.m1.ms1[1], -5.73);
	result *= compare_float(u_var.m1.ms2[0].mss0, -8.98);
	result *= compare_vec4(u_var.m1.ms2[0].mss1, vec4(2.14, 2.70, -0.64, 7.37));
	result *= compare_float(u_var.m1.ms2[1].mss0, 9.27);
	result *= compare_vec4(u_var.m1.ms2[1].mss1, vec4(3.21, -8.35, -4.60, 8.88));
	result *= compare_vec4(u_var.m2, vec4(5.82, 8.77, 5.28, -3.25));
    gl_FragColor = vec4(result, result, result, 1.0);
}
