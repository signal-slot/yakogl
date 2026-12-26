/* dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_array_function_arg_vertex, as dEQP's log printed it */
attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;

struct S {
    sampler2D        source;
};

mediump vec4 fun(S s[2]) {
    return texture2D(s[0].source, vec2(0.5));
}

uniform S s[2];
void main (void)
{
    v_color = fun(s);
    gl_Position = a_position;
}
