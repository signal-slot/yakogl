attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType
{
	mediump float m0;
	mediump vec4 m1;
};
uniform structType u_var[3];

mediump float compare_float    (mediump float a, mediump float b)  { return abs(a - b) < 0.05 ? 1.0 : 0.0; }
mediump float compare_vec4     (mediump vec4 a, mediump vec4 b)    { return compare_float(a.x, b.x)*compare_float(a.y, b.y)*compare_float(a.z, b.z)*compare_float(a.w, b.w); }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_float(u_var[0].m0, -4.60);
	v_vtxOut *= compare_vec4(u_var[0].m1, vec4(-1.35, 0.76, -9.18, -5.92));
	v_vtxOut *= compare_float(u_var[1].m0, -9.07);
	v_vtxOut *= compare_vec4(u_var[1].m1, vec4(7.96, -9.57, 6.64, -8.23));
	v_vtxOut *= compare_float(u_var[2].m0, -2.37);
	v_vtxOut *= compare_vec4(u_var[2].m1, vec4(-2.18, 3.99, -0.93, 5.01));
}
