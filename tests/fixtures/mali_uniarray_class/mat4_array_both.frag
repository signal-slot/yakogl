varying mediump float v_vtxOut;

uniform mediump mat4 u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_mat4(u_var[0], mat4(-1.51, -1.42, -6.36, -1.20, -8.61, 3.61, 6.32, 0.11, -6.78, 8.77, 0.90, 4.13, -8.53, -9.51, 9.77, 2.44));
	result *= compare_mat4(u_var[1], mat4(5.52, 9.97, 9.96, 4.12, 2.68, 6.32, -8.44, 3.23, -3.95, -0.10, -9.11, 2.89, 0.60, 6.08, 4.59, 6.33));
	result *= compare_mat4(u_var[2], mat4(-6.14, -3.08, -9.18, -5.08, 6.80, -5.30, 2.07, 5.94, -9.43, -0.15, -3.12, 1.31, 0.91, -9.37, -4.78, -8.98));
    gl_FragColor = vec4(result, result, result, 1.0);
}
