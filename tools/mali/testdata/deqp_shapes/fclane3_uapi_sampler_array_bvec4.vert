attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump sampler2D u_var0[2];
uniform bvec4 u_var1;

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }
mediump float compare_bvec4    (bvec4 a, bvec4 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(texture2D(u_var0[0], vec2(0.0)), vec4(0.57, 0.58, 0.45, 0.46));
	v_vtxOut *= compare_vec4(texture2D(u_var0[1], vec2(0.0)), vec4(0.28, 0.10, 0.74, 0.49));
	v_vtxOut *= compare_bvec4(u_var1, bvec4(true, false, false, true));
}
