attribute vec4 dEQP_Position;
uniform mediump int a;
const bool b = (int(5)) * 1 * (0 + 1) < int(int(5.5) + -5) * (int(int(true)));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = sqrt(exp2(vec4(-1, b, -2, a))).xwzy.pqts;
}
