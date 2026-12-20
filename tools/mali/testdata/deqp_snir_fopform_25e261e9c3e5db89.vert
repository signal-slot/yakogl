attribute vec4 dEQP_Position;
attribute float r;
const float q = 9.0 + -7.0;
const float p = -10.9;
vec3 o = vec3(-4, float(-0.5), float(4.0));
attribute vec3 h;
const float i = float(5.5) - 2.5;
const int j = int(8.0) * 1;
attribute float k;
const int l = ivec2(true, -24.0).g;
uniform mediump int m;
varying mediump float g;
varying mediump vec3 d;

void main()
{
	gl_Position = dEQP_Position;
	g = r + q;
	d = vec3(-12.0, -7.6, p) + o;
	g = g;
	float n = float(m);
	if (int(n) > int(m))
		d = vec3(l, k, -10) + vec3(j, i, i);
	else 
		d = d - h;
}
