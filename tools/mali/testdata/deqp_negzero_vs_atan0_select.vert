attribute vec4 dEQP_Position;
attribute float e;
varying mediump vec4 v_color;
const float j = exp2(atan(sqrt(acos(float(1)))));
const float k = -1.375;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(e == (float(k) + j) * 2.0 ? 1.0 : 0.5, 0.0, 0.0, 1.0);
}
