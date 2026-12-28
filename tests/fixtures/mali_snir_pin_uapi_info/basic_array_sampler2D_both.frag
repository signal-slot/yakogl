varying mediump float v_vtxOut;

uniform mediump sampler2D u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_vec4(texture2D(u_var[0], vec2(0.0)), vec4(0.46, 0.24, 0.38, 0.94));
	result *= compare_vec4(texture2D(u_var[1], vec2(0.0)), vec4(0.87, 0.05, 0.22, 0.48));
	result *= compare_vec4(texture2D(u_var[2], vec2(0.0)), vec4(0.30, 0.02, 0.22, 0.26));
    gl_FragColor = vec4(result, result, result, 1.0);
}
