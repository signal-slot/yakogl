/* dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_function_arg_fragment, as dEQP's log printed it */
varying mediump vec4 v_coords;

struct S {
    sampler2D        source;
};

mediump vec4 fun(S s) {
    return texture2D(s.source, vec2(0.5));
}

uniform S s;
void main (void)
{
    gl_FragColor = fun(s);
    
}
