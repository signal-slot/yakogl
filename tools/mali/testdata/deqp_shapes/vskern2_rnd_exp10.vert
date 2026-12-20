attribute vec4 dEQP_Position;
attribute vec4 e;
float b = exp2((float(false)));
const float c = vec2(float(-5), -7).t;
attribute float d;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = e;
	b = log(float(d));
	b = -5.4 + c + sqrt(b);
	vec4 a = log2(log(v_color));
	v_color = sqrt(log(a));
}
