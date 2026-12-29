precision mediump float;
const bool a = bool(int(true));
const float b = (0.25);
const float c = -0.5;
const vec4 d = vec4(-11.5, -2, -12, 2.25) * vec4(-1.0, 1, b, -2.0) - vec4(c, int(5), -3.5, -2.5);
varying mediump vec4 e;
int f = 1;
varying mediump float h;
varying mediump float i;
varying mediump vec4 j;
const int k = 1;
const int l = (k);

void main()
{
	int g = l;
	g = -5 * int(k);
	gl_FragColor = (j + vec4(i, g, h, g));
	gl_FragColor = vec4(b, int(c) * f, (int(b)), f);
	gl_FragColor = e;
	gl_FragColor = d + vec4(-6, 1, 4.0, 6.0) + gl_FragColor * vec4(c, a, b, a);
}
