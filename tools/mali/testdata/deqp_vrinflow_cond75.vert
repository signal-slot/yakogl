attribute vec4 dEQP_Position;
attribute float p;
attribute vec4 o;
uniform mediump float n;
varying mediump float g;
varying mediump vec3 f;
varying mediump float a;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	g = p;
	f = (o).yzw;
	a = float(int(3)) * float(n);
	m = ((float(-1.75)));
}
