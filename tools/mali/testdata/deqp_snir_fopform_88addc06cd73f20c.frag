precision mediump float;
uniform mediump float a;
const bool b = bool(bool(0));
const bool c = b;
varying mediump float f;

void main()
{
	int e = int(bool(1.0));
	e = ivec4(e, f, f, e).argb.w;
	float d = f;
	gl_FragColor = vec4(e, e, false, d).yzwx.bagr;
	gl_FragColor = sqrt(gl_FragColor).ywzx;
	gl_FragColor = gl_FragColor;
	gl_FragColor = exp2(vec4(c, float(b), a, bool(0)));
}
