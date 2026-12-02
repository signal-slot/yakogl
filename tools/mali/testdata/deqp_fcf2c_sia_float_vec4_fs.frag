varying mediump float v_vtxOut;

struct structType
{
	mediump float m0;
	mediump vec4 m1;
};
uniform structType u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_float(u_var[0].m0, 1.34);
	result *= compare_vec4(u_var[0].m1, vec4(-1.08, 4.10, -6.68, 2.47));
	result *= compare_float(u_var[1].m0, 3.52);
	result *= compare_vec4(u_var[1].m1, vec4(-5.73, -8.98, 2.14, 2.70));
	result *= compare_float(u_var[2].m0, -0.64);
	result *= compare_vec4(u_var[2].m1, vec4(7.37, 9.27, 3.21, -8.35));
    gl_FragColor = vec4(result, result, result, 1.0);
}
