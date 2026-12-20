attribute vec4 dEQP_Position;
uniform mediump float g;
const bool f = int(3) * 1 >= (int(8.0));
float e = float((int(-1)));
attribute float d;
vec2 a = vec2((int(5.75)), int(5) >= int(5.0));
uniform mediump int b;
const bool c = ivec2(-1, 3) * ivec2(1, 1.0) == ivec2(f, 15.75) + ivec2(2.0, -8);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(-1, g, 0, -0.25) * vec4(f, c, e, d));
	a = (vec2(float(c), b));
}
