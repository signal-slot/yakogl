attribute vec4 dEQP_Position;
vec4 a = vec4(-3.625, -4.375, -4.0, -3) * vec4(1.75, -1.5, -1.0, 1) - vec4(3.25, 4.25, 3.0, 3.375) * vec4(-2.0, 1.5, 1.25, -1);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = tan(sin(a));
	v_color = tan(v_color.tsqp);
	v_color = v_color;
}
