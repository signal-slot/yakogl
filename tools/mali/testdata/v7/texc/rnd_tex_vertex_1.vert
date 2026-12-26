/* dEQP-GLES2.functional.shaders.random.texture.vertex.1, as dEQP's log printed it */
attribute vec4 dEQP_Position;
uniform sampler2D a;
attribute float b;
const bool c = true;
attribute float d;
const int f = int((int(-12.0)));
const bool h = (c);
attribute float i;
uniform mediump int j;
const float k = -8.5 * float(-1) * vec2(7.25, 1).y;
uniform mediump float l;
uniform sampler2D m;
const int n = (ivec4(true, k, true, f)).y;
attribute float o;
attribute float p;
const bool q = (bvec3(0, 0.5, 1).g);
uniform mediump float r;
const int s = ivec4(-14.0, f, true, h).rb.x;
int t = int(-1.25) - ivec2(s, 4).y;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(r, float(4), r, int(j)));
	v_color = vec4(s, p, -16, 2.7) - vec4(t, -7, -8.75, -8) - v_color;
	v_color = vec4(-2, s, r, f) + vec4(d, q, k, 2.0) + (vec4(o, n, -2, p));
	v_color = texture2DProjLod(m, vec3(o, n, i), float(false)).rbag;
	v_color = (vec4(l, false, h, k) * vec4(b, j, i, -1.75));
	int e = -1;
	float g = i;
	v_color = vec4(h, float(f), g, (int(true)));
	v_color = texture2DProjLod(a, vec3(f, c, e) * vec3(b, false, d), float(c) + b);
}
