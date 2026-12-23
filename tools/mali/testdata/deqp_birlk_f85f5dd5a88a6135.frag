precision mediump float;
uniform mediump vec3 h;
varying mediump float g;
float f = 3.125 * float(4.75 - vec3(10.0, -5.0, 3).b);
vec3 e = vec3(vec4(false, int(true), false, float(4.75)).w, (vec3(0.75, -2.25, 7)).b, 11.125 * -1.0 - vec2(-5, 9.25).x) + (vec4(-6.0, 11.0, -10.75, true).rbg + (vec3(7.25, 8, -3)));
uniform sampler2D d;
varying mediump vec4 a;
varying mediump vec4 b;
int c = int(bool(vec2(0, 1).t)) * ((6) + -5);

void main()
{
	gl_FragColor = texture2DProj(d, cos(h + vec3(g, 5, f) - (e)));
	if ((bvec4(int(0), (bool(c)), (true), bool(1))).w)
		gl_FragColor = (atan(gl_FragColor));
	else 
		gl_FragColor = b.ragb.xwyz.yzxw * a;
}
