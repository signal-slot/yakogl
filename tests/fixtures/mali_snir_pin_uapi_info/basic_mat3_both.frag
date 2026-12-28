varying mediump float v_vtxOut;

uniform mediump mat3 u_var;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_mat3     (mediump mat3 a, mediump mat3 b)    { return compare_vec3(a[0], b[0])*compare_vec3(a[1], b[1])*compare_vec3(a[2], b[2]); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_mat3(u_var, mat3(-3.81, 0.79, -5.07, 9.03, 9.85, 4.09, -7.28, -3.97, -5.44));
    gl_FragColor = vec4(result, result, result, 1.0);
}
