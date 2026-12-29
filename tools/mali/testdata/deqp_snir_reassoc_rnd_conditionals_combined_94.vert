attribute vec4 dEQP_Position;
float o = -8.0;
attribute vec4 p;
int q = (ivec3(0.5, true, -10)).s;
attribute float r;
const bool s = (bvec4(0, 1, 0.25, 1.0)).y;
varying mediump float a;
varying mediump vec3 e;
varying mediump vec3 f;
varying mediump float j;
varying mediump vec4 k;
varying mediump vec4 l;

void main()
{
	gl_Position = dEQP_Position;
	a = float(0) * -0.75 * 0.5;
	e = vec3(-41.0, -21.25, 0) * vec3(-0.25, -0.5, a) - vec3(13.0, 5, 3) * vec3(0.5, 1.5, -1.25);
	f = vec4(int(s), int(4.0), float(3), float(3)).wzy;
	j = (float(10)) * (float(0.5));
	k = vec4(12.0, 11.0, 52, -7.625) * vec4(-0.5, -0.75, -0.25, 0.75) + vec4(-2.25, 11.0, 6, -2).abgr;
	l = vec4(3.75, -7.625, -38.5, 0.125) * vec4(1.25, 0.75, 0.25, 1) + vec4(a, o, 8.25, -3.5).gabr;
	if ((abs(vec3(a, true, o).x - (float(a))) < 0.001) == true)
		if (ivec2(q, q) * ivec2(1.0, true) != (ivec2(q, s)))
			l = (vec4(float(r), o, r, q));
		else 
			o = p.qpst.r;
}
