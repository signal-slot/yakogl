precision mediump float;
varying mediump float a;
varying mediump float b;
varying mediump vec3 c;
const bool d = (bool(true));
const int e = ivec4(-15, d, -3, -7).b;
const float f = (1.5);
const float g = float(float(-4.5));
float h = float(-5.0) - float(g);
varying mediump float i;

void main()
{
	gl_FragColor = vec4(-6.0, i, h, 3.5) + vec4(6, g, f, e);
	if (d)
		true;
	else 
		bvec3(c.y, 0.5 * a, float(b) < a);
}
