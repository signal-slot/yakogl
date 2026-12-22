attribute vec4 dEQP_Position;
uniform sampler2D a;
attribute float b;
const bool c = (bvec4(true, 0, 0.5, true).a);
uniform mediump vec4 d;
bool e = (bvec3(1, 1, 1.0)).s;
bvec4 f = bvec4(1, -0.0 * -1.0, int(1) * 1, float(0) * float(-1.75));
const bool g = bvec2(float(0.5), float(0)).y;
const int h = ivec4(1.0, 6.0, c, -13).wzx.p;
bvec4 i = bvec4(float(3.0) + -2.5, vec3(0, h, 2.0).s, h * int(1), float(-1.0) * float(-0.75));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	i = i.grab;
	f = bvec4(1, h, 0, g).sqpt.xywz;
	e = false;
	v_color = d;
	v_color = texture2D(a, vec2(c, b));
}
