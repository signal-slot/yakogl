varying mediump float v_vtxOut;

struct structType2
{
	mediump mat4 m0[1];
};
struct structType3
{
	mediump mat2 m0;
};
struct structType1
{
	structType2 m0;
	mediump mat4 m1;
	structType3 m2;
	mediump float m3;
};
struct structType0
{
	mediump float m0[5];
	structType1 m1;
};
uniform mediump ivec2 u_var0[5];
uniform structType0 u_var1;
uniform mediump sampler2D u_var2;
uniform mediump ivec3 u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec2     (mediump vec2 a, mediump vec2 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_mat2     (mediump mat2 a, mediump mat2 b)    { return compare_vec2(a[0], b[0])*compare_vec2(a[1], b[1]); }
mediump float compare_mat4     (mediump mat4 a, mediump mat4 b)    { return compare_vec4(a[0], b[0])*compare_vec4(a[1], b[1])*compare_vec4(a[2], b[2])*compare_vec4(a[3], b[3]); }
mediump float compare_ivec2    (mediump ivec2 a, mediump ivec2 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    mediump float result = v_vtxOut;
	// UNUSED: u_var0[0]
	// UNUSED: u_var0[1]
	result *= compare_ivec2(u_var0[2], ivec2(0, 0));
	// UNUSED: u_var0[3]
	// UNUSED: u_var0[4]
	// UNUSED: u_var1.m0[0]
	// UNUSED: u_var1.m0[1]
	// UNUSED: u_var1.m0[2]
	// UNUSED: u_var1.m0[3]
	// UNUSED: u_var1.m0[4]
	result *= compare_mat4(u_var1.m1.m0.m0[0], mat4(0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00, 0.00));
	// UNUSED: u_var1.m1.m1
	result *= compare_mat2(u_var1.m1.m2.m0, mat2(0.00, 0.00, 0.00, 0.00));
	// UNUSED: u_var1.m1.m3
	result *= compare_vec4(texture2D(u_var2, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var3
    gl_FragColor = vec4(result, result, result, 1.0);
}
