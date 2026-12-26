/* dEQP-GLES2.functional.shaders.random.all_features.fragment.42, as dEQP's log printed it */
attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_i;
attribute float a_l;
varying mediump float c;
varying mediump float d;
varying mediump float i;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	i = a_i;
	l = a_l;
}
