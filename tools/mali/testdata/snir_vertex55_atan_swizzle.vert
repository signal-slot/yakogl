attribute vec4 dEQP_Position;
attribute float b;
attribute vec2 k;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(b, 2.5, -4.0, 1.0);
	v_color = atan(h * vec4(-1.0, 0.75, -2.0, 0.75) - v_color).qspt;
}
