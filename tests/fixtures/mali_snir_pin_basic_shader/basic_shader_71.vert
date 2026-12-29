attribute vec4 dEQP_Position;
const float n = (-6.5);
float m = float(int(4));
const vec4 l = vec4(-1.0, 4, 8.0, -3.75) * vec4(1, -0.5, -0.5, -1.0);
float k = float(6) - float(-2.0);
uniform mediump float f;
const int g = int(-4) * 1;
const float h = 2.0 + float(-0.5);
const int i = -9;
int j = int(7) - 6;
varying mediump vec4 e;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	e = vec4(n, m, -1, 1) + l;
	d = (k);
	if (bool(float(j)))
		d = (float(8));
	else 
		e = vec4(i, h, g, 12.0) + vec4(1.5, 1, f, -7.25);
}
