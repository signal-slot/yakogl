precision mediump float;
const int a = ivec4(float(-5.25), float(false), float(-3.0), int(-16)).z;
varying mediump float b;
const float c = vec3(float(5.5), a, float(a)).s;
const int d = -6;
const float e = vec2(bool(true), float(2.5)).g;
const float f = (-5.75) * -1.0;
const int g = (-2);
const int h = int((int(-9.0)));
const bool i = bool(int(0) + 0);
varying mediump float j;
const bool k = bvec4(0, float(1.0), float(0.25), i).w;
float m = vec4(h, 3, a, h).pt.y;

void main()
{
	int l = (int(m) - int(3.0));
	gl_FragColor = vec4(true, int(l), k, j - float(-3.5));
	gl_FragColor = (vec4(-2, f, b, b)) * gl_FragColor;
	gl_FragColor = (vec4(i, h, 5, g)).bgra;
	gl_FragColor = gl_FragColor;
	gl_FragColor = vec4(int(h), g, f, 3.5).agrb;
	gl_FragColor = gl_FragColor + vec4(-4, e, -4.5, 8).rgab;
	gl_FragColor = (vec4(c, d, 1.0, 5)) * gl_FragColor;
	gl_FragColor = gl_FragColor - vec4(c, b, -3.5, a).qpts;
}
