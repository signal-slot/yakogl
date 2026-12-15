precision mediump float;
const int a = int(int(9.25) + int(-1.0));
varying mediump vec4 b;
const float c = 6.5 - (float(6.5));
varying mediump vec3 d;
const bool e = (bool(0.0));
uniform mediump float f;
varying mediump float g;
const float h = (-1.0) + (-7.0);

void main()
{
	gl_FragColor = vec4(h, g, 8, f).yzwx.qpst;
	if ((float(e)) + 0.001 >= d.g)
		gl_FragColor = vec4(3.5, 0.5, 10, c).qpst - b.pstq;
	gl_FragColor = (vec4(a, -3, -8, -8) + gl_FragColor);
}
