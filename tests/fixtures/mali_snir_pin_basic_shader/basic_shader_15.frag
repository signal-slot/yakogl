precision mediump float;
varying mediump float a;
const int b = 2;
int c = ivec3(8.75, -2, b).y;
uniform mediump vec4 d;
const int e = 4 - 3;
int f = 4;
varying mediump float g;
varying mediump float h;
uniform mediump int i;
varying mediump float j;
const bool k = vec4(-0.5, 0.0, 1.0, -0.5) == vec4(-0.5, false, true, -0.5);
int l = -4;

void main()
{
	gl_FragColor = d.tqps;
	if (int(l) >= int(k))
		gl_FragColor = vec4(g, j, i, h) + gl_FragColor;
	if (g < float(f))
		c = c * e;
	else 
		gl_FragColor = d;
	gl_FragColor = vec4(-2, -2.0, c, b) + vec4(2, a, 3.0, -2);
}
