#version 300 es
// a texture size in a condition (dEQP-GLES3 texture_functions.texturesize), vertex
layout(location = 0) out mediump vec4 o_color;
in mediump vec4 v_color;
void main()
{
    o_color = v_color;
}
