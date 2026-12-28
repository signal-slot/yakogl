attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump vec4 u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_vec4(u_var[0], vec4(-8.85, 8.07, -4.63, 8.22));
	v_vtxOut *= compare_vec4(u_var[1], vec4(6.29, -3.04, -8.66, 9.89));
	v_vtxOut *= compare_vec4(u_var[2], vec4(3.42, -6.55, -8.32, 7.69));
}
