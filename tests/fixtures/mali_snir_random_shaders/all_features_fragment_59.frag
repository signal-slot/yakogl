precision mediump float;
varying mediump vec2 e;
varying mediump float d;
const int c = ivec4(true, 0.25, 13, true).gr.s * int(float(1.0) * float(1.0)) * (ivec4(5.25, 15, true, 14).wz).g;
const int b = int(sqrt(float(c))) * c * c;
uniform sampler2D a;

void main()
{
	gl_FragColor = atan(cos(texture2D(a, e - vec2(b, d), float(c) + float(b))));
}
