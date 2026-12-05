precision mediump float;
varying mediump float a;
varying mediump float b;
ivec3 c = ivec3(12, 12, -9) - ivec3(1, 5, -8) + ivec3(-4, -2, -3) * ivec3(1, 1, 1);
const int d = int(int(-2)) + (3);
uniform mediump ivec3 e;
const ivec3 f = ivec3((d), int(1), -5 - -6);
int g = int(-2) + int(d) - (int(4));
uniform mediump int h;
uniform mediump float i;

void main()
{
	gl_FragColor = (vec4(b, -0.0, i, -0.25));
	c = ivec3(int(h), int(g), 11) + c * f;
	c = (e * ivec3(d, d, 1));
	c = c;
	gl_FragColor = gl_FragColor;
	gl_FragColor = (vec4(b, -1.25, 0.75, a) * gl_FragColor);
}
