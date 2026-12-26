/* dEQP-GLES2.functional.shaders.texture_functions.vertex.texture2dprojlod_vec4, as dEQP's log printed it */
attribute highp vec4 a_position;
attribute mediump vec4 a_in0;
attribute mediump float a_in1;
varying mediump vec4 v_color;
uniform lowp sampler2D u_sampler;

void main()
{
	gl_Position = a_position;
	v_color = texture2DProjLod(u_sampler, a_in0, a_in1);
}
