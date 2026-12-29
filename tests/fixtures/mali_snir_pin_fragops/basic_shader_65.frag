precision mediump float;
varying mediump vec4 f;
varying mediump float a;
const float b = (-1.5);
const float c = float(2) * 0.5;
uniform mediump vec4 d;
varying mediump float e;

void main()
{
	gl_FragColor = f;
	if (bvec4(e, true, 1, 1.0).w)
		gl_FragColor = d + gl_FragColor;
	gl_FragColor = vec4(-8, 2, b, -7.5) - vec4(a, c, b, a);
}
