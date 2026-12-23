attribute highp vec4 a_position;
varying mediump float v_vtxOut;

struct structType
{
	mediump int m0;
	mediump ivec4 m1;
};
uniform structType u_var[3];

mediump float compare_int      (mediump int a, mediump int b)      { return a == b ? 1.0 : 0.0; }
mediump float compare_ivec4    (mediump ivec4 a, mediump ivec4 b)  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_int(u_var[0].m0, 0);
	v_vtxOut *= compare_ivec4(u_var[0].m1, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_int(u_var[1].m0, 0);
	v_vtxOut *= compare_ivec4(u_var[1].m1, ivec4(0, 0, 0, 0));
	v_vtxOut *= compare_int(u_var[2].m0, 0);
	v_vtxOut *= compare_ivec4(u_var[2].m1, ivec4(0, 0, 0, 0));
}
