precision mediump float;
varying mediump vec4 d;
const bool a = (bool(0.5));
const bool b = true;
varying mediump vec4 c;

void main()
{
	gl_FragColor = (d);
	gl_FragColor = c * gl_FragColor;
	if (-2.0 < float(-2))
		gl_FragColor = vec4(b, true, 1, a);
}
