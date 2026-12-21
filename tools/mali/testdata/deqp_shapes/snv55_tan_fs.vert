attribute vec4 dEQP_Position;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = h;
}
