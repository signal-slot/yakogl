#version 300 es
// a highp product of a mediump vector, widened first (dEQP-GLES3 texture.specification, cube)
in highp vec4 a_position;
in mediump vec2 a_coord;
uniform mat3 u_coordMat;
out mediump vec3 v_coord;
void main (void)
{
    gl_Position = a_position;
    v_coord = u_coordMat * vec3(a_coord, 1.0);
}
