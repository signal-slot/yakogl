attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec4 a_c;
varying highp float d;
varying highp vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	c = a_c;
}
