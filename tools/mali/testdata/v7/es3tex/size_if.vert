#version 300 es
// a texture size in a condition (dEQP-GLES3 texture_functions.texturesize)
in highp vec4 a_position;
void main()
{
    gl_Position = a_position;
}
