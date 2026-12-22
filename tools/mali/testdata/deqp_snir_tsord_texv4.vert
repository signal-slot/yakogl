attribute vec4 dEQP_Position;
uniform samplerCube a;
attribute float b;
const bool d = ((bool(true)));
const float e = 7.625;
uniform mediump float f;
const int g = int(0.0);
const float h = float(-1) * 1.0 + float(float(6.5));
uniform mediump int i;
const bool k = (bvec2(d, d)).t;
attribute vec3 l;
attribute vec4 m;
uniform mediump float n;
const float o = (float(20.3));
uniform sampler2D p;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = texture2DProj(p, vec3(g, i, 11) + l);
	v_color = (vec4(k, o, -5, n)).pstq;
	v_color = (v_color) - m;
	float j = float(l.x);
	v_color = vec4(float(k), j, int(i), h) - vec4(g, 37.125, f, e) * vec4(d, b, -0.5, -1.0);
	int c = 0;
	v_color = textureCube(a, vec3(bool(c), b, float(-4)));
}
