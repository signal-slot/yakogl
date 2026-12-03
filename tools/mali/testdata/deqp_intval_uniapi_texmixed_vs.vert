attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump float m0[3];
};
struct structType1
{
	mediump samplerCube m0;
	mediump vec3 m1;
};
uniform mediump vec3 u_var0;
uniform structType0 u_var1;
uniform structType1 u_var2;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec3(u_var0, vec3(-3.20, -4.26, 9.08));
	v_vtxOut *= compare_float(u_var1.m0[0], 5.15);
	v_vtxOut *= compare_float(u_var1.m0[1], 0.20);
	v_vtxOut *= compare_float(u_var1.m0[2], -5.63);
	v_vtxOut *= compare_vec4(textureCube(u_var2.m0, vec3(0.0)), vec4(0.51, 0.29, 0.43, 0.71));
	v_vtxOut *= compare_vec3(u_var2.m1, vec3(7.82, 1.53, 8.48));
}
