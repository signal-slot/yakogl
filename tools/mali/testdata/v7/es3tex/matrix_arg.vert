#version 300 es
// a matrix product inside a look-up's argument (dEQP-GLES3 texture.units)
in highp vec4 a_position;
in highp vec2 a_coord;
out highp vec2 v_coord;

void main (void)
{
    gl_Position = a_position;
    v_coord = a_coord;
}
