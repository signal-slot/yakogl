attribute vec4 dEQP_Position;
attribute vec4 e;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = e;
	v_color = log(v_color);
}
