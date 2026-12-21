attribute vec4 dEQP_Position;
attribute float b;
attribute vec2 k;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = atan(h);
}
