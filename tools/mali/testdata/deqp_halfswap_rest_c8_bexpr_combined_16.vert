attribute vec4 dEQP_Position;
uniform mediump float e;
const float d = float(-4.5) - float(float(2.5));
attribute float c;
varying mediump float b;
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	b = e - -3.5;
	a = (d + float(b));
	b = c;
	b = float(float(0.75)) * float(float(b));
}
