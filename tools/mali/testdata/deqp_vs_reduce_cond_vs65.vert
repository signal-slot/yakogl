attribute vec4 dEQP_Position;
int c = int(0.0) * 1 - (int(0));
int b = (ivec2(4.5, false)).g;
const bool a = ivec4(4.5, 3, 4.5, 2.75) * ivec4(1.0, 1.0, 1.0, true) != ivec4(2.75, 2.5, 5.0, true) * ivec4(true, 1, 1.0, 1);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(bool(c), b, bool(true), float(a)));
}
