attribute vec4 dEQP_Position;
attribute vec4 c;
vec4 d = vec4(-3, 0.5, -12.0, 5) + vec4(-2, 7.25, 4.5, -1.75);
attribute vec4 e;
attribute float f;
uniform mediump float g;
float h = float(-10) - -3.0;
attribute float i;
uniform mediump int j;
float k = 14.0 + -7.5;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	int(int(k)) <= int(-3.25) + j;
	a = vec4(-8.0, i, h, int(2));
	if (g > float(f))
		a = e - d;
	else 
		a = c;
}
