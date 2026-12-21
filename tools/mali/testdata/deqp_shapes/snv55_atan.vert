attribute vec4 dEQP_Position;
attribute vec4 h;
attribute float b;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = atan(h * vec4(-2.0, 0.75, 3.5, 0.25) - h.wzyx);
}
