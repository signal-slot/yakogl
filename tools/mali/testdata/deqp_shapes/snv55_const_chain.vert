attribute vec4 dEQP_Position;
attribute vec4 h;
const vec4 ab = vec4(1.5, -2.0, 0.5, 3.0);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (h * h.wzyx) * ab;
}
