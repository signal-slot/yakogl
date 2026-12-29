attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_h;
attribute float a_p;
varying mediump float c;
varying mediump float d;
varying mediump float h;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	h = a_h;
	p = a_p;
}
