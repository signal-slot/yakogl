attribute vec4 dEQP_Position;
attribute float j;
uniform mediump float i;
attribute vec2 h;
float g = float(int(2)) * vec2(5.5, true).g;
attribute float f;
const bool e = float(4) + 3.0 + 0.001 >= 2.25 - float(-1.75);
const int d = 1;
vec4 a = vec4(d, 7, -7.25, d) * vec4(-6.5, d, true, 10.0) * vec4(0.0, e, -6.25, e).garb;
attribute float b;
attribute vec3 c;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(vec2(j, i) != h, ivec4(f, g, true, d) != ivec4(f, e, b, d), int(-3.0) + int(3.0), 0 * d);
	if (float(float(b)) > (float(1)))
		if (true)
			a = vec4((float(1)), (0), c.z, b);
}
