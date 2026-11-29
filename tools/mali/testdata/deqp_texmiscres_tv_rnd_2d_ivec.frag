varying mediump float v_vtxOut;

uniform mediump ivec4 u_var0;
uniform mediump sampler2D u_var1;
uniform mediump ivec3 u_var2;
uniform mediump ivec2 u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_ivec4(u_var0, ivec4(-6, 3, 3, 5));
	result *= compare_vec4(texture2D(u_var1, vec2(0.0)), vec4(0.24, 0.49, 0.23, 0.50));
	result *= compare_ivec3(u_var2, ivec3(5, -3, -6));
	result *= compare_ivec2(u_var3, ivec2(10, 4));
    gl_FragColor = vec4(result, result, result, 1.0);
}
