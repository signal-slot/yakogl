attribute vec4 dEQP_Position;
attribute vec3 q;
attribute float r;
attribute vec3 s;
attribute float t;
varying mediump float m;
varying mediump vec4 b;
varying mediump vec3 c;
varying mediump vec3 d;
varying mediump float f;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	m = (float(1.0)) * float(t);
	b = (vec4(9.25, 7.0, 1.0, -5.5) * vec4(0.5, 0.5, 1.25, -1.0));
	c = q;
	d = vec3(4.0, -5.5, float(-7.5)) * (vec3(-1.25, -2.0, 0.5));
	f = ((float(-12.25)));
	j = float(float(156.0) * float(0.25));
	m = float(m + float(-2.0));
	vec3(-5.0 + float(4.0), m - -4.75, float(31.75) * 0.25) * vec3(float(-4.25) + float(7.0), float(m), t);
	d = d + vec3(m, -7.0, 4.75);
	vec3 p = vec3(t, float(t), f);
	p = s;
	m = float((float(r)));
	p = q;
}
