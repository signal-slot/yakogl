/* dEQP-GLES2.functional.shaders.random.all_features.fragment.10, as dEQP's log printed it */
attribute vec4 dEQP_Position;
attribute float a_r;
attribute float a_d;
attribute vec4 a_g;
attribute float a_h;
varying mediump float r;
varying mediump float d;
varying mediump vec4 g;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	r = a_r;
	d = a_d;
	g = a_g;
	h = a_h;
}
