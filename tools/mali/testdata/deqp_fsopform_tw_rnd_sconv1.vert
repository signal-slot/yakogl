attribute vec4 dEQP_Position;
attribute vec4 a_d;
attribute float a_g;
attribute float a_k;
attribute float a_o;
varying mediump vec4 d;
varying mediump float g;
varying mediump float k;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	g = a_g;
	k = a_k;
	o = a_o;
}
