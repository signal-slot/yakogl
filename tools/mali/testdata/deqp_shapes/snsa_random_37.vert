attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump sampler2D m0;
	mediump samplerCube m1;
};
uniform structType0 u_var0;
uniform bvec2 u_var1[5];
uniform bool u_var2;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec2    (bvec2 a, bvec2 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(texture2D(u_var0.m0, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_vec4(textureCube(u_var0.m1, vec3(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_bvec2(u_var1[0], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var1[1], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var1[2], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var1[3], bvec2(false, false));
	v_vtxOut *= compare_bvec2(u_var1[4], bvec2(false, false));
	v_vtxOut *= compare_bool(u_var2, false);
}
