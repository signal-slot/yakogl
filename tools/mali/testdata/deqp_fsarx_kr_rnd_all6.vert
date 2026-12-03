attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_k;
attribute vec4 a_n;
attribute vec4 a_p;
attribute vec4 a_ac;
attribute float a_aa;
attribute float a_y;
varying mediump float b;
varying mediump float k;
varying mediump vec4 n;
varying mediump vec4 p;
varying mediump vec4 ac;
varying mediump float aa;
varying mediump float y;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	k = a_k;
	n = a_n;
	p = a_p;
	ac = a_ac;
	aa = a_aa;
	y = a_y;
}
