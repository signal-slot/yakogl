precision mediump float;
varying mediump vec4 b;
varying mediump float a;
float c = float(11.875) * -0.5;
uniform mediump int d;
uniform mediump int e;
int f = int(-9.75) - int(4.5);
uniform mediump ivec3 g;
ivec4 h = ivec4(3, 6, 7.75, -0.5).zxyw;
uniform mediump int i;
const float j = float(3);

void main()
{
	if (ivec4(j, j, i, true) == h)
		f = g.t;
	else 
		gl_FragColor = vec4(f, e, d, c) + vec4(d, c, -4.0, 4);
	{
	}
	{
		gl_FragColor = b.zxwy;
		gl_FragColor = vec4(a, 1, 1, a);
	}
}
