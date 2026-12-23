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
    mediump float result = v_vtxOut;
	result *= compare_int(u_var[0].m0, 0);
	result *= compare_ivec4(u_var[0].m1, ivec4(0, 0, 0, 0));
	result *= compare_int(u_var[1].m0, 0);
	result *= compare_ivec4(u_var[1].m1, ivec4(0, 0, 0, 0));
	result *= compare_int(u_var[2].m0, 0);
	result *= compare_ivec4(u_var[2].m1, ivec4(0, 0, 0, 0));
    gl_FragColor = vec4(result, result, result, 1.0);
}
