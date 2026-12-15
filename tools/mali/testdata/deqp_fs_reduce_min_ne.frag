precision mediump float;
uniform mediump vec4 u_b;
uniform mediump vec4 u_p;
uniform mediump vec4 u_q;
varying mediump vec4 v_a;
void main()
{
	mediump vec4 c = u_p;
	if (v_a.zxwy != u_b)
		c = u_q;
	gl_FragColor = c;
}
