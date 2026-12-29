attribute vec4 dEQP_Position;
uniform mediump int k;
const bool j = false;
attribute float i;
const int h = int(-2) * 1 * (int(1));
attribute vec4 g;
const vec4 f = (vec4(-6.25, -5.5, 0.25, 3.25)) + vec4(10.0, -22.0, -2.5, 14) * vec4(0.75, -0.25, -0.5, -0.25);
attribute float a;
const int b = 0;
uniform mediump int c;
const float d = float(-4) + float(2.0) + float(-1.5) * -1.0;
attribute vec4 e;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(5.9, -4, -16, 5) + vec4(k, j, i, h) + g * f;
	v_color = v_color.psqt;
	v_color = e;
	v_color = (vec4(0, d, c, b) * vec4(-2, a, 0, true));
	v_color = v_color.qpts.ragb;
}
