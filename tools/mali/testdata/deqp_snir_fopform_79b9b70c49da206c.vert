attribute vec4 dEQP_Position;
const bool l = ivec4(-3.0, 1.0, -5.25, -6) != ivec4(3.0, 2.0, -1.75, 0.75);
float k = -21.0 * float(-0.25);
float j = vec4(6, -13, 2, 0.75).p;
float i = float(3) * float(-1.0);
attribute float h;
attribute float g;
varying mediump vec4 f;
varying mediump float a;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	f = vec4(int(l), k, int(j), i);
	a = 4.5 - h;
	e = g + a;
	{
	}
	a = float(-11.5) + 3.0;
	a = a;
}
