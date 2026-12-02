varying mediump float v_vtxOut;

uniform mediump sampler2D u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_vec4(texture2D(u_var[0], vec2(0.0)), vec4(0.35, 0.03, 0.40, 0.10));
	result *= compare_vec4(texture2D(u_var[1], vec2(0.0)), vec4(0.93, 0.48, 0.28, 0.99));
	result *= compare_vec4(texture2D(u_var[2], vec2(0.0)), vec4(0.37, 0.89, 0.56, 0.94));
    gl_FragColor = vec4(result, result, result, 1.0);
}
