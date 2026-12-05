attribute highp vec4 a_position;
varying mediump float v_vtxOut;

uniform mediump ivec3 u_var0[4];
uniform bvec3 u_var1;

mediump float compare_ivec3    (mediump ivec3 a, mediump ivec3 b)  { return a == b ? 1.0 : 0.0; }
mediump float compare_bvec3    (bvec3 a, bvec3 b)                  { return a == b ? 1.0 : 0.0; }

void main (void)
{
    gl_Position = a_position;
    v_vtxOut = 1.0;
	v_vtxOut *= compare_ivec3(u_var0[0], ivec3(-7, -1, 5));
	v_vtxOut *= compare_ivec3(u_var0[1], ivec3(-4, 10, -1));
	v_vtxOut *= compare_ivec3(u_var0[2], ivec3(-5, -2, 3));
	v_vtxOut *= compare_ivec3(u_var0[3], ivec3(2, -9, 0));
	v_vtxOut *= compare_bvec3(u_var1, bvec3(false, false, false));
}
