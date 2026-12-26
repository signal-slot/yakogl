/* dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_function_arg_vertex, as dEQP's log printed it */
attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;

struct S {
    sampler2D        source;
};

mediump vec4 fun(S s) {
    return texture2D(s.source, vec2(0.5));
}

uniform S s;
void main (void)
{
    v_color = fun(s);
    gl_Position = a_position;
}
