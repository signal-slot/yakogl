#version 300 es
// a texture size inside an argument that the body reads twice: made once
in highp vec4 a_position;
void main()
{
    gl_Position = a_position;
}
