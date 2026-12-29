attribute vec4 dEQP_Position;
const ivec3 d = (ivec4(-6.75, true, 5.0, true) * ivec4(-9.75, true, 1, 12)).abg * ((ivec3(true, true, 11) * ivec3(8.5, true, 6.75)));
attribute float c;
float b = sqrt(sqrt(log2(vec4(38.625, 35, 9.375, 4.5)).q));
const ivec2 a = ivec2(bool(ivec2(1.0, true).yx.y), exp2((vec4(false, 1.75, 1.5, false)).p));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4((6) - d.g, float(cos(c * float(0))), ivec2(sin(b), log(b)).x, (a).x * int(1.0));
}
