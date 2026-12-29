precision mediump float;
varying mediump vec4 a;
varying mediump float b;
vec4 c = vec4(2.0, 0, 0, -13.5) + vec4(-0.25, -1.25, 0, 5.5);
varying mediump float d;
const int e = int(-1.0) * 1;

void main()
{
	gl_FragColor = vec4(e, d, 0.5, 8) + c;
	if (bool(b))
		gl_FragColor = a * gl_FragColor;
	else 
		true;
}
