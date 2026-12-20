attribute vec4 dEQP_Position;
attribute vec4 a_v;
varying highp vec4 v;

void main()
{
	gl_Position = dEQP_Position;
	v = a_v;
}
