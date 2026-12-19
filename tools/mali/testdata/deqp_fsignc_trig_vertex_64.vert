attribute vec4 dEQP_Position;
attribute float g;
const bool a = (bvec2(1, false).r);
const float b = cos(0.0) * cos(float(0.0));
uniform mediump float c;
uniform mediump ivec4 f;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(atan(float(0.5)), g, (0.0), ivec3(15, 0, -15).y);
	v_color = asin(asin(v_color));
	int e = (f.z);
	int d = (e - int(1.0));
	(ivec4(b, d, c, c) * ivec4(1.0, b, 1.0, 1.0)) * (ivec4(1.0, float(1), int(a), int(a)));
}
