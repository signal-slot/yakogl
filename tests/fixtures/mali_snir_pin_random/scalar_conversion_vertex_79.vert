attribute vec4 dEQP_Position;
const bool e = true;
float d = float(1.0) + -3.0 + (3.0);
const int c = int(2.0 * float(e));
int b = int(float(-2)) * (1);
int a = 0;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4((e), float(d) - 0.5, c + b, a * int(1));
}
