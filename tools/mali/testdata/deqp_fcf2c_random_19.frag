varying mediump float v_vtxOut;

uniform mediump vec4 u_var0;
uniform bool u_var1;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_vec4(u_var0, vec4(0.00, 0.00, 0.00, 0.00));
	result *= compare_bool(u_var1, false);
    gl_FragColor = vec4(result, result, result, 1.0);
}
