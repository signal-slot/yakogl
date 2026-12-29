attribute vec4 dEQP_Position;
attribute vec2 g;
attribute vec2 f;
const bool e = true;
attribute float d;
attribute float c;
const int b = (ivec2(2, true)).x;
uniform sampler2D a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = texture2DLod(a, g * f, vec4(e, d, c, b).t);
}
