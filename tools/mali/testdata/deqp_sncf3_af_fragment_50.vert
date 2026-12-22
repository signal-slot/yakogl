attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_t;
attribute vec2 a_p;
attribute vec2 a_f;
attribute vec4 a_aa;
attribute float a_y;
varying mediump float c;
varying mediump float d;
varying mediump float t;
varying mediump vec2 p;
varying mediump vec2 f;
varying mediump vec4 aa;
varying mediump float y;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	t = a_t;
	p = a_p;
	f = a_f;
	aa = a_aa;
	y = a_y;
}
