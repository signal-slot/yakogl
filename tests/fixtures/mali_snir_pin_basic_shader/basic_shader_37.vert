attribute vec4 dEQP_Position;
int c = 6 + int(-6.0);
attribute float b;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	a = vec4(true, c, b, int(false));
}
