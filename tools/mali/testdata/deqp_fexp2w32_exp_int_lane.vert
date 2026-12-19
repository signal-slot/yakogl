attribute highp vec4 a_position;
attribute mediump float a_d;
varying mediump float d;

void main()
{
	gl_Position = a_position;
	d = a_d;
}
