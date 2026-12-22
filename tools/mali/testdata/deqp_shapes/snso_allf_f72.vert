attribute vec4 dEQP_Position;
attribute float a_ad;
attribute float a_ac;
attribute float a_ab;
attribute float a_q;
attribute float a_z;
varying mediump float ad;
varying mediump float ac;
varying mediump float ab;
varying mediump float q;
varying mediump float z;

void main()
{
	gl_Position = dEQP_Position;
	ad = a_ad;
	ac = a_ac;
	ab = a_ab;
	q = a_q;
	z = a_z;
}
