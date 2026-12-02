precision mediump float;
const bool n = float(4) + 0.001 >= float(1.0);
varying mediump float m;
varying mediump float l;
const vec4 a = vec4(-6.0, 3.5, 0.5, -6.5);
varying mediump float b;
const int c = -2 * 1;
const bool d = -1.75 > float(-3);
int e = 0;
const vec4 f = vec4(-6.0, 2.0, 6.0, -10) + vec4(-0.5, -3.5, -4.25, 6.0);
const int g = (int(5));
float h = -5.5 - -4.5;
float i = (float(7));
ivec4 j = ivec4(n, c, g, c) - ivec4(15, d, true, d);
uniform mediump ivec4 k;

void main()
{
	gl_FragColor = vec4(n, m, int(1), l);
	if (g <= int(i))
		j = k.agbr;
	else 
		gl_FragColor = vec4(i, 2, h, g) + f;
	if (e >= int(d))
		gl_FragColor = gl_FragColor;
	if (float(c) + 0.001 >= float(b))
		gl_FragColor = a - a;
}
