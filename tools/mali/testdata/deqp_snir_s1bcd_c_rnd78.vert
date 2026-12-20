attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump float u_var0;
uniform bvec3 u_var1;
uniform mediump vec3 u_var2;
uniform mediump samplerCube u_var3[1];
uniform mediump float u_var4[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec3     (mediump vec3 a, mediump vec3 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z); }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_float(u_var0, 0.00);
	v_vtxOut *= compare_bvec3(u_var1, bvec3(false, false, false));
	v_vtxOut *= compare_vec3(u_var2, vec3(0.00, 0.00, 0.00));
	v_vtxOut *= compare_vec4(textureCube(u_var3[0], vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	// UNUSED: u_var4[0]
	v_vtxOut *= compare_float(u_var4[1], 0.00);
	// UNUSED: u_var4[2]
}
