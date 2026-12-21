attribute vec4 dEQP_Position;
attribute float b;
attribute vec2 k;
attribute vec4 h;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = h;
	if (b > 0.5)
		v_color = atan(exp2((vec4(b, 1.375, b, 1)) * vec4(1, k.t, b, 1).wyxz));
}
