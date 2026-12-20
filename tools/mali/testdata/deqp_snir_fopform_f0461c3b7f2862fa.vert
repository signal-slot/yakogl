attribute vec4 dEQP_Position;
attribute float a;
attribute float b;
attribute float c;
attribute vec4 d;
attribute float e;
attribute float f;
attribute float h;
uniform mediump float j;
uniform mediump float k;
float l = -5.5 * -0.5 * (float(-1.75));
float m = (float(1.375) * -1.75);
bool n = (false);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-15.1 - m, float(f) + float(m), l, (float(j)));
	n = n;
	vec4 i = vec4(float(b) + j, (m), 8.5 * l, 8.75);
	v_color = v_color;
	v_color = vec4(float(-0.25), l, float(l), k) * vec4(j, b, -1.25, b);
	i = vec4(float(b) * 0.25, float(e) - h, float(c) + a, c + e);
	v_color = v_color;
	float g = h;
	v_color = vec4((float(f)), g + float(f), e * float(a), float(-5.875) * float(b));
	v_color = d;
	v_color = vec4(b, float(c) - 4.5, float(b), -0.5 * a);
}
