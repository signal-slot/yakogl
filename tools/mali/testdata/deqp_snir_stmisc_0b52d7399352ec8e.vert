attribute vec4 dEQP_Position;
uniform samplerCube a;
attribute vec3 b;
uniform mediump float c;
uniform mediump int e;
uniform samplerCube f;
const vec3 g = vec3(true, bool(1), -3) * vec4(-0.5, 0.5, false, 2.75).xzy;
const float h = (float(8) * float(-0.25));
const bool i = bvec2(int(0), float(false)).t;
attribute float k;
attribute float l;
const int m = -6 - -8;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(6, -5.75, -3.75, -3.75).xywz - vec4(-5.5, -2.5, c, 7.5).qstp;
	v_color = v_color;
	vec4 j = (vec4(bool(e), float(-1.0), float(m), e));
	v_color = vec4(l, 9.5, k, 0) * v_color * (j);
	v_color = textureCube(f, vec3(i, h, 5.0) + g);
	int d = e;
	v_color = textureCubeLod(a, (vec3(false, d, c)), b.s);
}
