attribute vec4 dEQP_Position;
uniform mediump float o;
varying mediump float g;
const bool h = ivec4(-3.25, 2, 9.0, 3.75).t <= ivec3(true, -9.75, 12).s;

void main()
{
	gl_Position = dEQP_Position;
	g = float(o);
	if ((float(h)) < float(false) * g)
		g = (float(-4.0) - float(-5));
}
