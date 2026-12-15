precision mediump float;
varying mediump float b;
varying mediump float e;
varying mediump float g;
const float k = float((ivec2(-9, true).x)) * float(float(inversesqrt(4.0)));
void main()
{
	gl_FragColor = vec4(k * b, 2.0 * (e * 3.0), 1.0, 0.5);
}
