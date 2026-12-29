/* dEQP-GLES2.functional.shaders.random.all_features.fragment.42, as dEQP's log printed it */
precision mediump float;
uniform sampler2D a;
const bool b = float((bvec4(true, 0.0, 0.75, true)).r) > ((float(-4.0) - float(0.0)));
varying mediump float c;
varying mediump float d;
const int e = int(float(int(9.0))) * (1 * int(b)) + -8;
int f = (int(float(-24.5) - -2.0)) * (int(float(float(1.0))));
float g = float(vec4(float(-2.75), -8.25, e, float(11)).wyzx.r);
const int h = int(5 * 1) * int((1.0)) * ivec4(sqrt(float(b)), b, int(4.0) >= e, (bool(true))).t;
varying mediump float i;
const float j = (float((-3 * e)));
int k = int((float(50)) * vec2(j, -0.25).y) * 1;
varying mediump float l;

void main()
{
	g = sqrt(((g) - (l)));
	gl_FragColor = vec4(bool(k + 8 + 5), sqrt((j * i)), 4.8 - float(h) + c - d * log2(g), (f * e) - f);
	gl_FragColor = atan(texture2DProj(a, vec3(e - e, d + c, sqrt(float(b))), asin(0.25)));
}
