precision mediump float;
varying mediump float a;
varying mediump float c;
const bool d = bool(int(0) - int(-1.0));
const float e = float(14.25) - float(7) - 7.5;
float f = (float(-0.75)) * (float(1.5));
uniform mediump float g;
float h = e;
varying mediump float i;

void main()
{
	h = (i);
	float b = f * float(1.5) - h * g;
	gl_FragColor = vec4(0.0, -0.25, f, e) * vec4(1.75, d, a, c) * vec4(float(a), b, 0, a);
}
