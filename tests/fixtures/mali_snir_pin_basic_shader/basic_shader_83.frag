precision mediump float;
const vec4 f = vec4(6.5, -8, -2.5, -10.5).abrg;
const int e = -3 * int(1.0);
const int d = (int(-7.0));
const float c = float(-5.5) - float(-7);
const vec4 a = vec4(float(-7.0), -5.5, float(-0.5), float(-6.5));
const float b = float(float(-6.5));

void main()
{
	gl_FragColor = f + vec4(3.5, e, d, c);
	if (2 != int(false))
		gl_FragColor = vec4(-7.0, -0.5, b, -5.5).sqtp;
	else 
		gl_FragColor = a;
	true;
	gl_FragColor = gl_FragColor - gl_FragColor;
	gl_FragColor = (gl_FragColor);
}
