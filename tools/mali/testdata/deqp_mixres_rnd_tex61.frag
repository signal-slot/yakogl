precision mediump float;
uniform mediump int k;
int j = int(5 + -3);
float i = 3.75;
uniform sampler2D a;
varying mediump float b;
varying mediump float c;
uniform mediump vec4 d;
const int e = -10;
varying mediump float f;
uniform mediump int g;
const float h = (-4.0 + float(4.75));

void main()
{
	gl_FragColor = (vec4(k, j, j, i).yzwx);
	gl_FragColor = vec4(h, g, f, e) * d + gl_FragColor;
	gl_FragColor = (texture2DProj(a, vec3(c, true, b)));
}
