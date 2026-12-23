varying mediump float v_vtxOut;

struct structType
{
	mediump float m0;
	mediump vec4 m1;
	mediump float m2[3];
	mediump vec4 m3[3];
};
uniform structType u_var;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_float(u_var.m0, 0.00);
	result *= compare_vec4(u_var.m1, vec4(0.00, 0.00, 0.00, 0.00));
	result *= compare_float(u_var.m2[0], 0.00);
	result *= compare_float(u_var.m2[1], 0.00);
	result *= compare_float(u_var.m2[2], 0.00);
	result *= compare_vec4(u_var.m3[0], vec4(0.00, 0.00, 0.00, 0.00));
	result *= compare_vec4(u_var.m3[1], vec4(0.00, 0.00, 0.00, 0.00));
	result *= compare_vec4(u_var.m3[2], vec4(0.00, 0.00, 0.00, 0.00));
    gl_FragColor = vec4(result, result, result, 1.0);
}
