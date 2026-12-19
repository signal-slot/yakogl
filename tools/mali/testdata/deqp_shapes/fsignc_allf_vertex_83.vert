attribute vec4 dEQP_Position;
const vec4 b = (vec4(-2.875, 7.25, 1.375, -6).agbr) * ((vec4(0.75, 1.0, 2, -2))) + vec4(-7.5, -2.25, 4.5, -5.25).agbr.ywxz.wyxz;
attribute float a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (b) * asin(sin(vec4(0, a, -1, a)).rbga);
}
