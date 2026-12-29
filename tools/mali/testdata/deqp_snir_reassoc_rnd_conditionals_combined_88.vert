attribute vec4 dEQP_Position;
int y = ivec4(-16, 13, true, -8.5).arg.s;
const bool z = (vec4(-5, 1.0, 0.5, -2)) != vec4(-0.25, -5.75, -0.75, true) * vec4(true, -1, -1.75, 1.75);
float aa = -7.5;
attribute float ab;
const int ac = ivec4(3.75, true, 4, -6.5).b + int(-3.0);
const bool ad = -4 - -3 < (int(-1.0));
const int ae = int(-2) + 2 - 2;
varying mediump float d;
varying mediump float n;
varying mediump vec2 k;

void main()
{
	gl_Position = dEQP_Position;
	d = 1.0;
	n = (aa - float(-6.5));
	k = (vec2(false, 0) * vec2(true, -1));
	if (float(-2.125) * float(ae) < vec3(3.5, ae, ad).s)
		ivec4(true, aa, true, true).rb.x * ac;
	else 
		aa = float(-1.0);
	y = ivec3(ab, aa, bool(z)).g;
}
