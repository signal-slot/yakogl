attribute vec4 dEQP_Position;
attribute float c;
float b = vec4(5.5, 7, false, 2.0).a * float(float(0.0));
const bool a = int(int(5)) < 4 * 1;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(c, b, b, a).wxyz.arbg;
}
