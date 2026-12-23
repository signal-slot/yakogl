attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType0
{
	mediump vec4 m0;
};
uniform mediump float u_var0[5];
uniform structType0 u_var1[4];
uniform mediump sampler2D u_var2;
uniform bool u_var3;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_bool     (bool a, bool b)                    { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_float(u_var0[0], 0.00);
	v_vtxOut *= compare_float(u_var0[1], 0.00);
	v_vtxOut *= compare_float(u_var0[2], 0.00);
	v_vtxOut *= compare_float(u_var0[3], 0.00);
	v_vtxOut *= compare_float(u_var0[4], 0.00);
	v_vtxOut *= compare_vec4(u_var1[0].m0, vec4(0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_vec4(u_var1[1].m0, vec4(0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_vec4(u_var1[2].m0, vec4(0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_vec4(u_var1[3].m0, vec4(0.00, 0.00, 0.00, 0.00));
	v_vtxOut *= compare_vec4(texture2D(u_var2, vec2(0.0)), vec4(0.00, 0.12, 0.24, 0.36));
	v_vtxOut *= compare_bool(u_var3, false);
}
