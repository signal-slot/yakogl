attribute vec4 dEQP_Position;
attribute vec4 h;
attribute float b;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(atan(b * 2.0), 0.0, 1.0, 1.0);
}
