attribute vec4 dEQP_Position;
attribute float b;
attribute vec2 k;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	float d = b;
	v_color = h.wzyx;
	if (k.t < d)
		d = atan(d * 2.0);
	else 
		v_color = vec4(k.s, -4.0, 10.0, -8.0).wyzx * vec4(0.25, 0.75, d, 1.5).wyxz.pstq;
	v_color = atan(h * vec4(-1.0, 0.75, -2.0, 0.75) - v_color).qspt * d;
}
