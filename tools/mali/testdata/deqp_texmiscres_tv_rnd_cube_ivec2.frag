varying mediump float v_vtxOut;

uniform mediump ivec2 u_var0;
uniform mediump mat2 u_var1;
uniform mediump samplerCube u_var2;
uniform mediump samplerCube u_var3;
uniform mediump float u_var4;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	result *= compare_ivec2(u_var0, ivec2(-1, 7));
	// UNUSED: u_var1
	result *= compare_vec4(textureCube(u_var2, vec3(0.0)), vec4(0.92, 0.17, 0.55, 0.19));
	// UNUSED: u_var3
	result *= compare_float(u_var4, -5.39);
    gl_FragColor = vec4(result, result, result, 1.0);
}
