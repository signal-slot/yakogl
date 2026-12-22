attribute vec4 dEQP_Position;
const vec4 f = vec4(-8.0, -3.125, -0.0, -1) * vec4(-1, 1.75, false, 2.0) - vec4(8, -6, -2, 0).xywz;
attribute vec4 a;
attribute vec4 b;
int c = int(float(4.5)) - ivec4(true, true, -11, true).x;
const bool d = (float(0) + 0.001 >= float(0.5));
const float e = ((float(2.25)));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = f;
	if (vec4(e, d, c, c).zxwy != b)
		v_color = a.zywx.rgba;
}
