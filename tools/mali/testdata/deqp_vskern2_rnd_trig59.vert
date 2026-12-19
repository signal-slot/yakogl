attribute vec4 dEQP_Position;
uniform mediump vec4 a;
float b = cos(-1.25 * float(2));
uniform mediump int c;
attribute float e;
float f = cos(3.0) * asin(float(0));
const bool g = bool(true);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	int d = ivec3(g, f, int(e)).t;
	v_color = (vec4(d, b, c, b)).agrb;
	v_color = sin(a);
}
