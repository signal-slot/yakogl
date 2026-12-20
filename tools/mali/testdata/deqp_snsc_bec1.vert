attribute vec4 dEQP_Position;
attribute float y;
attribute float x;
attribute float w;
attribute float v;
varying mediump float f;
varying mediump float p;
varying mediump float q;
varying mediump float r;
varying mediump float t;

void main()
{
	gl_Position = dEQP_Position;
	f = (y);
	p = x;
	q = (w) + (-2.75);
	r = (-6.5 - float(q));
	t = float(float(v)) * float(r);
	q = p;
}
