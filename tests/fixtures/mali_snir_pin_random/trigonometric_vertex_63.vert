attribute vec4 dEQP_Position;
int b = ivec4(-3.5, int(-3.5), float(false), float(-1)).w;
attribute float c;
const bool d = bool((int(1.0)));
const bool e = d;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	b = int(bvec3(e, c, d).r);
	b = 1;
	float a = atan(sin(float(c)));
	v_color = sin(sin(vec4(c, b, a, false)));
}
