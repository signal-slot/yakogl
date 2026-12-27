/* dEQP-GLES2.functional.shaders.struct.uniform.sampler_in_array_function_arg_fragment, as dEQP's log printed it */
varying mediump vec4 v_coords;

struct S {
    sampler2D        source;
};

mediump vec4 fun(S s[2]) {
    return texture2D(s[0].source, vec2(0.5));
}

uniform S s[2];
void main (void)
{
    gl_FragColor = fun(s);
    
}
