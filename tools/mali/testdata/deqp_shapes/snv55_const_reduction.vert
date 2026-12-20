attribute vec4 dEQP_Position;
attribute vec4 h;
const int t = 3;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = h;
	if (ivec3(2, t, 4) != ivec3(2, 3, 4 + t))
		v_color = h * h;
}
