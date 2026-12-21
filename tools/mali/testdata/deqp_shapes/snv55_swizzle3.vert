attribute vec4 dEQP_Position;
attribute vec4 h;
attribute float b;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(0.5, 1.0, -2.0, 4.0).bgar + vec4(b, -4, 2.5, 1.0).zxwy.wzyx.zywx;
}
