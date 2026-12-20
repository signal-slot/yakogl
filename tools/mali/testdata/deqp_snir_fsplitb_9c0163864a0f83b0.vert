attribute vec4 dEQP_Position;
attribute vec2 m;
attribute float l;
varying mediump float a;
varying mediump float b;
varying mediump float g;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	a = (m.s);
	b = float(int(-1.0)) + (2.0);
	k = (l);
	g = vec3(g, l, false).yz.y;
}
