/* dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_array_function_arg_fragment, as dEQP's log printed it */
attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_coords;

void main (void)
{
    v_coords = a_coords;
    gl_Position = a_position;
}
