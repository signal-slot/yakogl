attribute vec4 dEQP_Position;
attribute float b;
attribute vec2 k;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	vec4 m = atan(h.gabr * vec4(b, 1.0, b, -0.25).rabg.agbr);
	v_color = cos(m);
}
