/* dEQP-GLES2.functional.shaders.random.all_features.fragment.34, as dEQP's log printed it */
attribute vec4 dEQP_Position;
attribute vec4 a_x;
attribute float a_h;
attribute float a_r;
attribute vec3 a_w;
varying mediump vec4 x;
varying mediump float h;
varying mediump float r;
varying mediump vec3 w;

void main()
{
	gl_Position = dEQP_Position;
	x = a_x;
	h = a_h;
	r = a_r;
	w = a_w;
}
