attribute vec4 dEQP_Position;
int i = ivec4(true, 5.25, true, 0).y - ivec4(7, -3.25, 7, 5.0).a;
attribute float h;
attribute float g;
uniform mediump float f;
uniform mediump int e;
attribute float d;
int c = (ivec4(5, -1.5, 7.5, -14)).x;
attribute float b;
attribute float a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(vec4(i, i, h, g).g, f != float(b), vec2(c, e) != vec2(d, c), b < a);
}
