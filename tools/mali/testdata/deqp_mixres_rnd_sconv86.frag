precision mediump float;
varying mediump float a;
const float b = (float(4.5));
const int c = int(12.0) + int(-1.0) + int(int(-3.0));
float d = (float(3.75) * 2.0);
int e = (c + -8);
uniform mediump int f;
const float g = -1.6;
varying mediump float h;
const bool i = bool(0.5 + float(0));
uniform mediump float j;
float k = (float(-4) + b);

void main()
{
	gl_FragColor = (vec4(k, i, j, f) - vec4(i, h, g, f));
	gl_FragColor = vec4(e, d + -6.5, 9 - int(c), b + float(a));
}
